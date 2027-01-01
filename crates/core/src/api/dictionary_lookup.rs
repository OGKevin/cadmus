//! Companion-only DictionaryLookup service.
//!
//! Registered on the Companion listener only and needs the PIN. The handler
//! uses the dictionaries the e-reader has loaded, through a shared handle, so
//! a lookup does not go through the main loop.

use crate::dictionary::{
    DictionaryAnswer, DictionaryId, Limits, LoadedDictionaries, LookupProblem, MAX_WORD_BYTES,
    SharedDictionaries, Spelling,
};
use cadmus_api_proto::cadmus::api::public::v1::{
    DictionaryEntry, DictionaryLookup, DictionaryMatches, LookUpRequest, LookUpResponse,
    LookupProblem as ProtoProblem, SuggestRequest, SuggestResponse,
};
use connectrpc::{ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult};

/// Limits for one `LookUp` answer, so that it stays small enough to send: at
/// most 32 entries per dictionary and 2 MiB of headword and body bytes across
/// all dictionaries.
const LIMITS: Limits = Limits {
    entries_per_dictionary: 32,
    bytes: 2 * 1024 * 1024,
};

/// Companion-only DictionaryLookup handler.
///
/// Passes the requested dictionary, or all of them including those still
/// waiting for indexing, to the same lookup the e-reader uses, with [`LIMITS`].
/// Without a match it adds similar spellings; suggestions come from
/// `LoadedDictionaries::suggest`.
pub(super) struct DictionaryLookupRpc {
    dictionaries: SharedDictionaries,
}

impl DictionaryLookupRpc {
    pub(super) fn new(dictionaries: SharedDictionaries) -> Self {
        Self { dictionaries }
    }

    /// Similar spellings are added only when no searched dictionary had a
    /// match, also when its entries were left out by the limits.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub(super) async fn lookup(
        &self,
        word: &str,
        dictionary: &str,
    ) -> Result<LookUpResponse, ConnectError> {
        check_length(word)?;
        let loaded = self.dictionaries.current();
        let ids = requested_ids(&loaded, dictionary)?;
        let answers = loaded.look_up(word, &ids, Spelling::Exact, LIMITS).await;
        let similar = if answers.iter().any(|answer| answer.matched) {
            Vec::new()
        } else {
            loaded.similar_words(word, &ids).await
        };
        Ok(LookUpResponse {
            dictionaries: answers.into_iter().map(dictionary_matches).collect(),
            similar,
            ..Default::default()
        })
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub(super) async fn suggest(
        &self,
        prefix: &str,
        dictionary: &str,
    ) -> Result<SuggestResponse, ConnectError> {
        check_length(prefix)?;
        let loaded = self.dictionaries.current();
        let ids = requested_ids(&loaded, dictionary)?;
        Ok(SuggestResponse {
            words: loaded.suggest(prefix, &ids).await,
            ..Default::default()
        })
    }
}

/// A word or prefix that is empty or larger than 256 bytes fails with
/// `invalid_argument`.
fn check_length(text: &str) -> Result<(), ConnectError> {
    if text.is_empty() || text.len() > MAX_WORD_BYTES {
        return Err(ConnectError::invalid_argument(
            "word or prefix must be 1 to 256 bytes",
        ));
    }
    Ok(())
}

/// Returns the requested dictionary, or all of them for an empty ID. An
/// unknown ID fails with `not_found`.
fn requested_ids(
    loaded: &LoadedDictionaries,
    dictionary: &str,
) -> Result<Vec<DictionaryId>, ConnectError> {
    if dictionary.is_empty() {
        return Ok(loaded.ids());
    }
    loaded
        .find_id(dictionary)
        .map(|id| vec![id])
        .ok_or_else(|| ConnectError::not_found("dictionary not found"))
}

fn dictionary_matches(answer: DictionaryAnswer) -> DictionaryMatches {
    DictionaryMatches {
        dictionary: answer.dictionary.to_string(),
        entries: answer
            .entries
            .into_iter()
            .map(|entry| DictionaryEntry {
                headword: entry.headword,
                body: entry.body,
                ..Default::default()
            })
            .collect(),
        problem: answer
            .problem
            .map(problem_proto)
            .unwrap_or(ProtoProblem::Unspecified)
            .into(),
        truncated: answer.truncated,
        ..Default::default()
    }
}

fn problem_proto(problem: LookupProblem) -> ProtoProblem {
    match problem {
        LookupProblem::Indexing => ProtoProblem::Indexing,
        LookupProblem::Unreadable => ProtoProblem::Unreadable,
    }
}

impl DictionaryLookup for DictionaryLookupRpc {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn look_up<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, LookUpRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<LookUpResponse> + Send + use<'a>>> + Send
    {
        let word = request.word.to_owned();
        let dictionary = request.dictionary.to_owned();
        async move {
            self.lookup(&word, &dictionary)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn suggest<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, SuggestRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SuggestResponse> + Send + use<'a>>> + Send
    {
        let prefix = request.prefix.to_owned();
        let dictionary = request.dictionary.to_owned();
        async move {
            self.suggest(&prefix, &dictionary)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }
}

#[cfg(test)]
mod tests;
