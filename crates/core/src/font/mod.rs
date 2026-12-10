mod freetype_sys;
mod harfbuzz_sys;

use self::freetype_sys::*;
use self::harfbuzz_sys::*;

use crate::color::{BLACK, Color};
use crate::framebuffer::{Framebuffer, noise_bit};
use crate::geom::{Point, Vec2};
use crate::helpers::IsHidden;
use anyhow::{Error, format_err};
use globset::GlobBuilder;
use rustc_hash::FxHashMap;
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::path::PathBuf;
use std::ptr;
use std::rc::Rc;
use std::str;
use thiserror::Error;
use tracing::{error, warn};
use walkdir::WalkDir;

// Font sizes in 1/64th of a point
pub const FONT_SIZES: [u32; 3] = [349, 524, 629];

pub const KEYBOARD_FONT_SIZES: [u32; 2] = [337, 843];

pub const DISPLAY_FONT_SIZE: u32 = 2516;

pub const NORMAL_STYLE: Style = Style::new();

pub const SPECIAL_STYLE: Style = Style {
    style: FontStyle::Italic,
    ..Style::new()
};

pub const KBD_CHAR: Style = Style {
    family: Family::Keyboard,
    size: KEYBOARD_FONT_SIZES[1],
    ..Style::new()
};

pub const KBD_LABEL: Style = Style {
    family: Family::Keyboard,
    size: FONT_SIZES[0],
    ..Style::new()
};

pub const DISPLAY_STYLE: Style = Style {
    family: Family::Display,
    size: DISPLAY_FONT_SIZE,
    ..Style::new()
};

pub fn md_title(dpi: u16, screen_width: u32) -> Style {
    // Compute the ratio between the physical width of the
    // current device and that of the Aura ONE.
    let ratio = (screen_width as f32 * 300.0) / (dpi as f32 * 1404.0);
    let size = ((FONT_SIZES[2] as f32 * ratio) as u32).clamp(FONT_SIZES[1], FONT_SIZES[2]);
    Style {
        family: Family::Serif,
        size,
        style: FontStyle::Italic,
        ..Style::new()
    }
}

pub const MD_AUTHOR: Style = Style {
    family: Family::Serif,
    ..Style::new()
};

pub const MD_YEAR: Style = NORMAL_STYLE;

pub const MD_KIND: Style = Style {
    size: FONT_SIZES[0],
    weight: 700.0,
    ..Style::new()
};

pub const MD_SIZE: Style = Style {
    size: FONT_SIZES[0],
    ..Style::new()
};

// Registered OpenType design-variation axis tags. These are four-byte arrays
// that can be interpreted as a string of four ASCII characters. All OpenType
// tags use big-endian byte order.

/// Italic axis: controls the transition between upright and italic forms.
const TAG_ITAL: u32 = tag(b'i', b't', b'a', b'l');
/// Optical size axis: adjusts glyph designs for the intended point size.
const TAG_OPSZ: u32 = tag(b'o', b'p', b's', b'z');
/// Slant axis: varies between upright and slanted text.
const TAG_SLNT: u32 = tag(b's', b'l', b'n', b't');
/// Width axis: controls glyph width.
const TAG_WDTH: u32 = tag(b'w', b'd', b't', b'h');
/// Weight axis: controls stroke thickness and varies from lighter to blacker.
const TAG_WGHT: u32 = tag(b'w', b'g', b'h', b't');

#[cfg(any(not(target_os = "linux"), target_arch = "arm"))]
#[link(name = "mupdf")]
unsafe extern "C" {
    // Based on the outputs of:
    // arm-linux-gnueabihf-readelf -Ws ./libs/libmupdf.so | grep '\b_binary_' | \
    // grep -v '_size$' | awk '{print $8, strtonum($3)-1}' | sort -u
    pub static _binary_DroidSansFallback_ttf: [libc::c_uchar; 3556308];
    pub static _binary_NotoEmoji_Regular_ttf: [libc::c_uchar; 418804];
    pub static _binary_NotoMusic_Regular_otf: [libc::c_uchar; 60812];
    pub static _binary_NotoNaskhArabic_Regular_otf: [libc::c_uchar; 119664];
    pub static _binary_NotoNastaliqUrdu_Regular_otf: [libc::c_uchar; 373220];
    pub static _binary_NotoSans_Regular_otf: [libc::c_uchar; 290336];
    pub static _binary_NotoSansAdlam_Regular_otf: [libc::c_uchar; 33448];
    pub static _binary_NotoSansAnatolianHieroglyphs_Regular_otf: [libc::c_uchar; 134420];
    pub static _binary_NotoSansAvestan_Regular_otf: [libc::c_uchar; 9300];
    pub static _binary_NotoSansBamum_Regular_otf: [libc::c_uchar; 103668];
    pub static _binary_NotoSansBassaVah_Regular_otf: [libc::c_uchar; 6300];
    pub static _binary_NotoSansBatak_Regular_otf: [libc::c_uchar; 11108];
    pub static _binary_NotoSansBhaiksuki_Regular_otf: [libc::c_uchar; 121620];
    pub static _binary_NotoSansBrahmi_Regular_otf: [libc::c_uchar; 29544];
    pub static _binary_NotoSansBuginese_Regular_otf: [libc::c_uchar; 6256];
    pub static _binary_NotoSansBuhid_Regular_otf: [libc::c_uchar; 5076];
    pub static _binary_NotoSansCanadianAboriginal_Regular_otf: [libc::c_uchar; 38068];
    pub static _binary_NotoSansCarian_Regular_otf: [libc::c_uchar; 5592];
    pub static _binary_NotoSansCaucasianAlbanian_Regular_otf: [libc::c_uchar; 17388];
    pub static _binary_NotoSansChakma_Regular_otf: [libc::c_uchar; 29488];
    pub static _binary_NotoSansCham_Regular_otf: [libc::c_uchar; 21224];
    pub static _binary_NotoSansCherokee_Regular_otf: [libc::c_uchar; 57308];
    pub static _binary_NotoSansChorasmian_Regular_otf: [libc::c_uchar; 12460];
    pub static _binary_NotoSansCoptic_Regular_otf: [libc::c_uchar; 21380];
    pub static _binary_NotoSansCuneiform_Regular_otf: [libc::c_uchar; 416308];
    pub static _binary_NotoSansCypriot_Regular_otf: [libc::c_uchar; 7024];
    pub static _binary_NotoSansCyproMinoan_Regular_otf: [libc::c_uchar; 8568];
    pub static _binary_NotoSansDeseret_Regular_otf: [libc::c_uchar; 9016];
    pub static _binary_NotoSansDuployan_Regular_otf: [libc::c_uchar; 10276];
    pub static _binary_NotoSansEgyptianHieroglyphs_Regular_otf: [libc::c_uchar; 362960];
    pub static _binary_NotoSansElbasan_Regular_otf: [libc::c_uchar; 8684];
    pub static _binary_NotoSansElymaic_Regular_otf: [libc::c_uchar; 7620];
    pub static _binary_NotoSansGlagolitic_Regular_otf: [libc::c_uchar; 17176];
    pub static _binary_NotoSansGothic_Regular_otf: [libc::c_uchar; 5416];
    pub static _binary_NotoSansGunjalaGondi_Regular_otf: [libc::c_uchar; 32372];
    pub static _binary_NotoSansHanifiRohingya_Regular_otf: [libc::c_uchar; 16576];
    pub static _binary_NotoSansHanunoo_Regular_otf: [libc::c_uchar; 6596];
    pub static _binary_NotoSansHatran_Regular_otf: [libc::c_uchar; 4324];
    pub static _binary_NotoSansImperialAramaic_Regular_otf: [libc::c_uchar; 5436];
    pub static _binary_NotoSansInscriptionalPahlavi_Regular_otf: [libc::c_uchar; 5464];
    pub static _binary_NotoSansInscriptionalParthian_Regular_otf: [libc::c_uchar; 6788];
    pub static _binary_NotoSansJavanese_Regular_otf: [libc::c_uchar; 86944];
    pub static _binary_NotoSansKaithi_Regular_otf: [libc::c_uchar; 39756];
    pub static _binary_NotoSansKawi_Regular_otf: [libc::c_uchar; 30940];
    pub static _binary_NotoSansKayahLi_Regular_otf: [libc::c_uchar; 7100];
    pub static _binary_NotoSansKharoshthi_Regular_otf: [libc::c_uchar; 27708];
    pub static _binary_NotoSansKhudawadi_Regular_otf: [libc::c_uchar; 14764];
    pub static _binary_NotoSansLepcha_Regular_otf: [libc::c_uchar; 18832];
    pub static _binary_NotoSansLimbu_Regular_otf: [libc::c_uchar; 10040];
    pub static _binary_NotoSansLinearA_Regular_otf: [libc::c_uchar; 33640];
    pub static _binary_NotoSansLinearB_Regular_otf: [libc::c_uchar; 36892];
    pub static _binary_NotoSansLisu_Regular_otf: [libc::c_uchar; 5688];
    pub static _binary_NotoSansLycian_Regular_otf: [libc::c_uchar; 4108];
    pub static _binary_NotoSansLydian_Regular_otf: [libc::c_uchar; 4088];
    pub static _binary_NotoSansMahajani_Regular_otf: [libc::c_uchar; 10136];
    pub static _binary_NotoSansMandaic_Regular_otf: [libc::c_uchar; 13160];
    pub static _binary_NotoSansManichaean_Regular_otf: [libc::c_uchar; 16496];
    pub static _binary_NotoSansMarchen_Regular_otf: [libc::c_uchar; 69240];
    pub static _binary_NotoSansMasaramGondi_Regular_otf: [libc::c_uchar; 23052];
    pub static _binary_NotoSansMath_Regular_otf: [libc::c_uchar; 258796];
    pub static _binary_NotoSansMedefaidrin_Regular_otf: [libc::c_uchar; 27060];
    pub static _binary_NotoSansMeeteiMayek_Regular_otf: [libc::c_uchar; 13056];
    pub static _binary_NotoSansMendeKikakui_Regular_otf: [libc::c_uchar; 19664];
    pub static _binary_NotoSansMeroitic_Regular_otf: [libc::c_uchar; 19980];
    pub static _binary_NotoSansMiao_Regular_otf: [libc::c_uchar; 26460];
    pub static _binary_NotoSansModi_Regular_otf: [libc::c_uchar; 29412];
    pub static _binary_NotoSansMongolian_Regular_otf: [libc::c_uchar; 111040];
    pub static _binary_NotoSansMro_Regular_otf: [libc::c_uchar; 5608];
    pub static _binary_NotoSansMultani_Regular_otf: [libc::c_uchar; 7852];
    pub static _binary_NotoSansNabataean_Regular_otf: [libc::c_uchar; 6448];
    pub static _binary_NotoSansNagMundari_Regular_otf: [libc::c_uchar; 8612];
    pub static _binary_NotoSansNandinagari_Regular_otf: [libc::c_uchar; 86940];
    pub static _binary_NotoSansNewa_Regular_otf: [libc::c_uchar; 99568];
    pub static _binary_NotoSansNewTaiLue_Regular_otf: [libc::c_uchar; 10884];
    pub static _binary_NotoSansNKo_Regular_otf: [libc::c_uchar; 15164];
    pub static _binary_NotoSansNushu_Regular_otf: [libc::c_uchar; 72472];
    pub static _binary_NotoSansOgham_Regular_otf: [libc::c_uchar; 3720];
    pub static _binary_NotoSansOlChiki_Regular_otf: [libc::c_uchar; 7024];
    pub static _binary_NotoSansOldHungarian_Regular_otf: [libc::c_uchar; 44628];
    pub static _binary_NotoSansOldItalic_Regular_otf: [libc::c_uchar; 6360];
    pub static _binary_NotoSansOldNorthArabian_Regular_otf: [libc::c_uchar; 6132];
    pub static _binary_NotoSansOldPermic_Regular_otf: [libc::c_uchar; 8512];
    pub static _binary_NotoSansOldPersian_Regular_otf: [libc::c_uchar; 9856];
    pub static _binary_NotoSansOldSogdian_Regular_otf: [libc::c_uchar; 12260];
    pub static _binary_NotoSansOldSouthArabian_Regular_otf: [libc::c_uchar; 4624];
    pub static _binary_NotoSansOldTurkic_Regular_otf: [libc::c_uchar; 6884];
    pub static _binary_NotoSansOsage_Regular_otf: [libc::c_uchar; 9292];
    pub static _binary_NotoSansOsmanya_Regular_otf: [libc::c_uchar; 6784];
    pub static _binary_NotoSansPahawhHmong_Regular_otf: [libc::c_uchar; 13024];
    pub static _binary_NotoSansPalmyrene_Regular_otf: [libc::c_uchar; 8480];
    pub static _binary_NotoSansPauCinHau_Regular_otf: [libc::c_uchar; 8124];
    pub static _binary_NotoSansPhagsPa_Regular_otf: [libc::c_uchar; 24036];
    pub static _binary_NotoSansPhoenician_Regular_otf: [libc::c_uchar; 5288];
    pub static _binary_NotoSansPsalterPahlavi_Regular_otf: [libc::c_uchar; 12748];
    pub static _binary_NotoSansRejang_Regular_otf: [libc::c_uchar; 6440];
    pub static _binary_NotoSansRunic_Regular_otf: [libc::c_uchar; 7200];
    pub static _binary_NotoSansSamaritan_Regular_otf: [libc::c_uchar; 9024];
    pub static _binary_NotoSansSaurashtra_Regular_otf: [libc::c_uchar; 16020];
    pub static _binary_NotoSansSharada_Regular_otf: [libc::c_uchar; 32824];
    pub static _binary_NotoSansShavian_Regular_otf: [libc::c_uchar; 5468];
    pub static _binary_NotoSansSiddham_Regular_otf: [libc::c_uchar; 91992];
    pub static _binary_NotoSansSignWriting_Regular_otf: [libc::c_uchar; 2780224];
    pub static _binary_NotoSansSogdian_Regular_otf: [libc::c_uchar; 48356];
    pub static _binary_NotoSansSoraSompeng_Regular_otf: [libc::c_uchar; 6332];
    pub static _binary_NotoSansSoyombo_Regular_otf: [libc::c_uchar; 52036];
    pub static _binary_NotoSansSundanese_Regular_otf: [libc::c_uchar; 9420];
    pub static _binary_NotoSansSylotiNagri_Regular_otf: [libc::c_uchar; 12852];
    pub static _binary_NotoSansSymbols_Regular_otf: [libc::c_uchar; 109696];
    pub static _binary_NotoSansSymbols2_Regular_otf: [libc::c_uchar; 375388];
    pub static _binary_NotoSansSyriac_Regular_otf: [libc::c_uchar; 124756];
    pub static _binary_NotoSansTagalog_Regular_otf: [libc::c_uchar; 5500];
    pub static _binary_NotoSansTagbanwa_Regular_otf: [libc::c_uchar; 5356];
    pub static _binary_NotoSansTaiLe_Regular_otf: [libc::c_uchar; 8616];
    pub static _binary_NotoSansTaiTham_Regular_otf: [libc::c_uchar; 76880];
    pub static _binary_NotoSansTaiViet_Regular_otf: [libc::c_uchar; 12280];
    pub static _binary_NotoSansTakri_Regular_otf: [libc::c_uchar; 17864];
    pub static _binary_NotoSansTangsa_Regular_otf: [libc::c_uchar; 16908];
    pub static _binary_NotoSansThaana_Regular_otf: [libc::c_uchar; 12392];
    pub static _binary_NotoSansTifinagh_Regular_otf: [libc::c_uchar; 24776];
    pub static _binary_NotoSansTirhuta_Regular_otf: [libc::c_uchar; 52432];
    pub static _binary_NotoSansUgaritic_Regular_otf: [libc::c_uchar; 5048];
    pub static _binary_NotoSansVai_Regular_otf: [libc::c_uchar; 24088];
    pub static _binary_NotoSansWancho_Regular_otf: [libc::c_uchar; 15140];
    pub static _binary_NotoSansWarangCiti_Regular_otf: [libc::c_uchar; 23484];
    pub static _binary_NotoSansYi_Regular_otf: [libc::c_uchar; 92164];
    pub static _binary_NotoSansZanabazarSquare_Regular_otf: [libc::c_uchar; 13804];
    pub static _binary_NotoSerif_Regular_otf: [libc::c_uchar; 289412];
    pub static _binary_NotoSerifAhom_Regular_otf: [libc::c_uchar; 14516];
    pub static _binary_NotoSerifArmenian_Regular_otf: [libc::c_uchar; 14160];
    pub static _binary_NotoSerifBalinese_Regular_otf: [libc::c_uchar; 32348];
    pub static _binary_NotoSerifBengali_Regular_otf: [libc::c_uchar; 101332];
    pub static _binary_NotoSerifDevanagari_Regular_otf: [libc::c_uchar; 169744];
    pub static _binary_NotoSerifDivesAkuru_Regular_otf: [libc::c_uchar; 27972];
    pub static _binary_NotoSerifDogra_Regular_otf: [libc::c_uchar; 19944];
    pub static _binary_NotoSerifEthiopic_Regular_otf: [libc::c_uchar; 113328];
    pub static _binary_NotoSerifGeorgian_Regular_otf: [libc::c_uchar; 31988];
    pub static _binary_NotoSerifGrantha_Regular_otf: [libc::c_uchar; 368396];
    pub static _binary_NotoSerifGujarati_Regular_otf: [libc::c_uchar; 64848];
    pub static _binary_NotoSerifGurmukhi_Regular_otf: [libc::c_uchar; 26992];
    pub static _binary_NotoSerifHebrew_Regular_otf: [libc::c_uchar; 15320];
    pub static _binary_NotoSerifKannada_Regular_otf: [libc::c_uchar; 89032];
    pub static _binary_NotoSerifKhitanSmallScript_Regular_otf: [libc::c_uchar; 508920];
    pub static _binary_NotoSerifKhmer_Regular_otf: [libc::c_uchar; 40436];
    pub static _binary_NotoSerifKhojki_Regular_otf: [libc::c_uchar; 60112];
    pub static _binary_NotoSerifLao_Regular_otf: [libc::c_uchar; 16196];
    pub static _binary_NotoSerifMakasar_Regular_otf: [libc::c_uchar; 5864];
    pub static _binary_NotoSerifMalayalam_Regular_otf: [libc::c_uchar; 45668];
    pub static _binary_NotoSerifMyanmar_Regular_otf: [libc::c_uchar; 127564];
    pub static _binary_NotoSerifNyiakengPuachueHmong_Regular_otf: [libc::c_uchar; 12208];
    pub static _binary_NotoSerifOldUyghur_Regular_otf: [libc::c_uchar; 15620];
    pub static _binary_NotoSerifOriya_Regular_otf: [libc::c_uchar; 105824];
    pub static _binary_NotoSerifSinhala_Regular_otf: [libc::c_uchar; 74924];
    pub static _binary_NotoSerifTamil_Regular_otf: [libc::c_uchar; 33752];
    pub static _binary_NotoSerifTelugu_Regular_otf: [libc::c_uchar; 82032];
    pub static _binary_NotoSerifThai_Regular_otf: [libc::c_uchar; 17556];
    pub static _binary_NotoSerifTibetan_Regular_otf: [libc::c_uchar; 334156];
    pub static _binary_NotoSerifToto_Regular_otf: [libc::c_uchar; 5732];
    pub static _binary_NotoSerifVithkuqi_Regular_otf: [libc::c_uchar; 42508];
    pub static _binary_NotoSerifYezidi_Regular_otf: [libc::c_uchar; 8664];
}

#[cfg(all(target_os = "linux", not(target_arch = "arm")))]
#[link(name = "mupdf")]
unsafe extern "C" {
    pub static _binary_resources_fonts_droid_DroidSansFallback_ttf_start: [libc::c_uchar; 3556308];
    pub static _binary_resources_fonts_noto_NotoEmoji_Regular_ttf_start: [libc::c_uchar; 418804];
    pub static _binary_resources_fonts_noto_NotoMusic_Regular_otf_start: [libc::c_uchar; 60812];
    pub static _binary_resources_fonts_noto_NotoNaskhArabic_Regular_otf_start:
        [libc::c_uchar; 119664];
    pub static _binary_resources_fonts_noto_NotoNastaliqUrdu_Regular_otf_start:
        [libc::c_uchar; 373220];
    pub static _binary_resources_fonts_noto_NotoSans_Regular_otf_start: [libc::c_uchar; 290336];
    pub static _binary_resources_fonts_noto_NotoSansAdlam_Regular_otf_start: [libc::c_uchar; 33448];
    pub static _binary_resources_fonts_noto_NotoSansAnatolianHieroglyphs_Regular_otf_start:
        [libc::c_uchar; 134420];
    pub static _binary_resources_fonts_noto_NotoSansAvestan_Regular_otf_start:
        [libc::c_uchar; 9300];
    pub static _binary_resources_fonts_noto_NotoSansBamum_Regular_otf_start:
        [libc::c_uchar; 103668];
    pub static _binary_resources_fonts_noto_NotoSansBassaVah_Regular_otf_start:
        [libc::c_uchar; 6300];
    pub static _binary_resources_fonts_noto_NotoSansBatak_Regular_otf_start: [libc::c_uchar; 11108];
    pub static _binary_resources_fonts_noto_NotoSansBhaiksuki_Regular_otf_start:
        [libc::c_uchar; 121620];
    pub static _binary_resources_fonts_noto_NotoSansBrahmi_Regular_otf_start:
        [libc::c_uchar; 29544];
    pub static _binary_resources_fonts_noto_NotoSansBuginese_Regular_otf_start:
        [libc::c_uchar; 6256];
    pub static _binary_resources_fonts_noto_NotoSansBuhid_Regular_otf_start: [libc::c_uchar; 5076];
    pub static _binary_resources_fonts_noto_NotoSansCanadianAboriginal_Regular_otf_start:
        [libc::c_uchar; 38068];
    pub static _binary_resources_fonts_noto_NotoSansCarian_Regular_otf_start: [libc::c_uchar; 5592];
    pub static _binary_resources_fonts_noto_NotoSansCaucasianAlbanian_Regular_otf_start:
        [libc::c_uchar; 17388];
    pub static _binary_resources_fonts_noto_NotoSansChakma_Regular_otf_start:
        [libc::c_uchar; 29488];
    pub static _binary_resources_fonts_noto_NotoSansCham_Regular_otf_start: [libc::c_uchar; 21224];
    pub static _binary_resources_fonts_noto_NotoSansCherokee_Regular_otf_start:
        [libc::c_uchar; 57308];
    pub static _binary_resources_fonts_noto_NotoSansChorasmian_Regular_otf_start:
        [libc::c_uchar; 12460];
    pub static _binary_resources_fonts_noto_NotoSansCoptic_Regular_otf_start:
        [libc::c_uchar; 21380];
    pub static _binary_resources_fonts_noto_NotoSansCuneiform_Regular_otf_start:
        [libc::c_uchar; 416308];
    pub static _binary_resources_fonts_noto_NotoSansCypriot_Regular_otf_start:
        [libc::c_uchar; 7024];
    pub static _binary_resources_fonts_noto_NotoSansCyproMinoan_Regular_otf_start:
        [libc::c_uchar; 8568];
    pub static _binary_resources_fonts_noto_NotoSansDeseret_Regular_otf_start:
        [libc::c_uchar; 9016];
    pub static _binary_resources_fonts_noto_NotoSansDuployan_Regular_otf_start:
        [libc::c_uchar; 10276];
    pub static _binary_resources_fonts_noto_NotoSansEgyptianHieroglyphs_Regular_otf_start:
        [libc::c_uchar; 362960];
    pub static _binary_resources_fonts_noto_NotoSansElbasan_Regular_otf_start:
        [libc::c_uchar; 8684];
    pub static _binary_resources_fonts_noto_NotoSansElymaic_Regular_otf_start:
        [libc::c_uchar; 7620];
    pub static _binary_resources_fonts_noto_NotoSansGlagolitic_Regular_otf_start:
        [libc::c_uchar; 17176];
    pub static _binary_resources_fonts_noto_NotoSansGothic_Regular_otf_start: [libc::c_uchar; 5416];
    pub static _binary_resources_fonts_noto_NotoSansGunjalaGondi_Regular_otf_start:
        [libc::c_uchar; 32372];
    pub static _binary_resources_fonts_noto_NotoSansHanifiRohingya_Regular_otf_start:
        [libc::c_uchar; 16576];
    pub static _binary_resources_fonts_noto_NotoSansHanunoo_Regular_otf_start:
        [libc::c_uchar; 6596];
    pub static _binary_resources_fonts_noto_NotoSansHatran_Regular_otf_start: [libc::c_uchar; 4324];
    pub static _binary_resources_fonts_noto_NotoSansImperialAramaic_Regular_otf_start:
        [libc::c_uchar; 5436];
    pub static _binary_resources_fonts_noto_NotoSansInscriptionalPahlavi_Regular_otf_start:
        [libc::c_uchar; 5464];
    pub static _binary_resources_fonts_noto_NotoSansInscriptionalParthian_Regular_otf_start:
        [libc::c_uchar; 6788];
    pub static _binary_resources_fonts_noto_NotoSansJavanese_Regular_otf_start:
        [libc::c_uchar; 86944];
    pub static _binary_resources_fonts_noto_NotoSansKaithi_Regular_otf_start:
        [libc::c_uchar; 39756];
    pub static _binary_resources_fonts_noto_NotoSansKawi_Regular_otf_start: [libc::c_uchar; 30940];
    pub static _binary_resources_fonts_noto_NotoSansKayahLi_Regular_otf_start:
        [libc::c_uchar; 7100];
    pub static _binary_resources_fonts_noto_NotoSansKharoshthi_Regular_otf_start:
        [libc::c_uchar; 27708];
    pub static _binary_resources_fonts_noto_NotoSansKhudawadi_Regular_otf_start:
        [libc::c_uchar; 14764];
    pub static _binary_resources_fonts_noto_NotoSansLepcha_Regular_otf_start:
        [libc::c_uchar; 18832];
    pub static _binary_resources_fonts_noto_NotoSansLimbu_Regular_otf_start: [libc::c_uchar; 10040];
    pub static _binary_resources_fonts_noto_NotoSansLinearA_Regular_otf_start:
        [libc::c_uchar; 33640];
    pub static _binary_resources_fonts_noto_NotoSansLinearB_Regular_otf_start:
        [libc::c_uchar; 36892];
    pub static _binary_resources_fonts_noto_NotoSansLisu_Regular_otf_start: [libc::c_uchar; 5688];
    pub static _binary_resources_fonts_noto_NotoSansLycian_Regular_otf_start: [libc::c_uchar; 4108];
    pub static _binary_resources_fonts_noto_NotoSansLydian_Regular_otf_start: [libc::c_uchar; 4088];
    pub static _binary_resources_fonts_noto_NotoSansMahajani_Regular_otf_start:
        [libc::c_uchar; 10136];
    pub static _binary_resources_fonts_noto_NotoSansMandaic_Regular_otf_start:
        [libc::c_uchar; 13160];
    pub static _binary_resources_fonts_noto_NotoSansManichaean_Regular_otf_start:
        [libc::c_uchar; 16496];
    pub static _binary_resources_fonts_noto_NotoSansMarchen_Regular_otf_start:
        [libc::c_uchar; 69240];
    pub static _binary_resources_fonts_noto_NotoSansMasaramGondi_Regular_otf_start:
        [libc::c_uchar; 23052];
    pub static _binary_resources_fonts_noto_NotoSansMath_Regular_otf_start: [libc::c_uchar; 258796];
    pub static _binary_resources_fonts_noto_NotoSansMedefaidrin_Regular_otf_start:
        [libc::c_uchar; 27060];
    pub static _binary_resources_fonts_noto_NotoSansMeeteiMayek_Regular_otf_start:
        [libc::c_uchar; 13056];
    pub static _binary_resources_fonts_noto_NotoSansMendeKikakui_Regular_otf_start:
        [libc::c_uchar; 19664];
    pub static _binary_resources_fonts_noto_NotoSansMeroitic_Regular_otf_start:
        [libc::c_uchar; 19980];
    pub static _binary_resources_fonts_noto_NotoSansMiao_Regular_otf_start: [libc::c_uchar; 26460];
    pub static _binary_resources_fonts_noto_NotoSansModi_Regular_otf_start: [libc::c_uchar; 29412];
    pub static _binary_resources_fonts_noto_NotoSansMongolian_Regular_otf_start:
        [libc::c_uchar; 111040];
    pub static _binary_resources_fonts_noto_NotoSansMro_Regular_otf_start: [libc::c_uchar; 5608];
    pub static _binary_resources_fonts_noto_NotoSansMultani_Regular_otf_start:
        [libc::c_uchar; 7852];
    pub static _binary_resources_fonts_noto_NotoSansNabataean_Regular_otf_start:
        [libc::c_uchar; 6448];
    pub static _binary_resources_fonts_noto_NotoSansNagMundari_Regular_otf_start:
        [libc::c_uchar; 8612];
    pub static _binary_resources_fonts_noto_NotoSansNandinagari_Regular_otf_start:
        [libc::c_uchar; 86940];
    pub static _binary_resources_fonts_noto_NotoSansNewa_Regular_otf_start: [libc::c_uchar; 99568];
    pub static _binary_resources_fonts_noto_NotoSansNewTaiLue_Regular_otf_start:
        [libc::c_uchar; 10884];
    pub static _binary_resources_fonts_noto_NotoSansNKo_Regular_otf_start: [libc::c_uchar; 15164];
    pub static _binary_resources_fonts_noto_NotoSansNushu_Regular_otf_start: [libc::c_uchar; 72472];
    pub static _binary_resources_fonts_noto_NotoSansOgham_Regular_otf_start: [libc::c_uchar; 3720];
    pub static _binary_resources_fonts_noto_NotoSansOlChiki_Regular_otf_start:
        [libc::c_uchar; 7024];
    pub static _binary_resources_fonts_noto_NotoSansOldHungarian_Regular_otf_start:
        [libc::c_uchar; 44628];
    pub static _binary_resources_fonts_noto_NotoSansOldItalic_Regular_otf_start:
        [libc::c_uchar; 6360];
    pub static _binary_resources_fonts_noto_NotoSansOldNorthArabian_Regular_otf_start:
        [libc::c_uchar; 6132];
    pub static _binary_resources_fonts_noto_NotoSansOldPermic_Regular_otf_start:
        [libc::c_uchar; 8512];
    pub static _binary_resources_fonts_noto_NotoSansOldPersian_Regular_otf_start:
        [libc::c_uchar; 9856];
    pub static _binary_resources_fonts_noto_NotoSansOldSogdian_Regular_otf_start:
        [libc::c_uchar; 12260];
    pub static _binary_resources_fonts_noto_NotoSansOldSouthArabian_Regular_otf_start:
        [libc::c_uchar; 4624];
    pub static _binary_resources_fonts_noto_NotoSansOldTurkic_Regular_otf_start:
        [libc::c_uchar; 6884];
    pub static _binary_resources_fonts_noto_NotoSansOsage_Regular_otf_start: [libc::c_uchar; 9292];
    pub static _binary_resources_fonts_noto_NotoSansOsmanya_Regular_otf_start:
        [libc::c_uchar; 6784];
    pub static _binary_resources_fonts_noto_NotoSansPahawhHmong_Regular_otf_start:
        [libc::c_uchar; 13024];
    pub static _binary_resources_fonts_noto_NotoSansPalmyrene_Regular_otf_start:
        [libc::c_uchar; 8480];
    pub static _binary_resources_fonts_noto_NotoSansPauCinHau_Regular_otf_start:
        [libc::c_uchar; 8124];
    pub static _binary_resources_fonts_noto_NotoSansPhagsPa_Regular_otf_start:
        [libc::c_uchar; 24036];
    pub static _binary_resources_fonts_noto_NotoSansPhoenician_Regular_otf_start:
        [libc::c_uchar; 5288];
    pub static _binary_resources_fonts_noto_NotoSansPsalterPahlavi_Regular_otf_start:
        [libc::c_uchar; 12748];
    pub static _binary_resources_fonts_noto_NotoSansRejang_Regular_otf_start: [libc::c_uchar; 6440];
    pub static _binary_resources_fonts_noto_NotoSansRunic_Regular_otf_start: [libc::c_uchar; 7200];
    pub static _binary_resources_fonts_noto_NotoSansSamaritan_Regular_otf_start:
        [libc::c_uchar; 9024];
    pub static _binary_resources_fonts_noto_NotoSansSaurashtra_Regular_otf_start:
        [libc::c_uchar; 16020];
    pub static _binary_resources_fonts_noto_NotoSansSharada_Regular_otf_start:
        [libc::c_uchar; 32824];
    pub static _binary_resources_fonts_noto_NotoSansShavian_Regular_otf_start:
        [libc::c_uchar; 5468];
    pub static _binary_resources_fonts_noto_NotoSansSiddham_Regular_otf_start:
        [libc::c_uchar; 91992];
    pub static _binary_resources_fonts_noto_NotoSansSignWriting_Regular_otf_start:
        [libc::c_uchar; 2780224];
    pub static _binary_resources_fonts_noto_NotoSansSogdian_Regular_otf_start:
        [libc::c_uchar; 48356];
    pub static _binary_resources_fonts_noto_NotoSansSoraSompeng_Regular_otf_start:
        [libc::c_uchar; 6332];
    pub static _binary_resources_fonts_noto_NotoSansSoyombo_Regular_otf_start:
        [libc::c_uchar; 52036];
    pub static _binary_resources_fonts_noto_NotoSansSundanese_Regular_otf_start:
        [libc::c_uchar; 9420];
    pub static _binary_resources_fonts_noto_NotoSansSylotiNagri_Regular_otf_start:
        [libc::c_uchar; 12852];
    pub static _binary_resources_fonts_noto_NotoSansSymbols_Regular_otf_start:
        [libc::c_uchar; 109696];
    pub static _binary_resources_fonts_noto_NotoSansSymbols2_Regular_otf_start:
        [libc::c_uchar; 375388];
    pub static _binary_resources_fonts_noto_NotoSansSyriac_Regular_otf_start:
        [libc::c_uchar; 124756];
    pub static _binary_resources_fonts_noto_NotoSansTagalog_Regular_otf_start:
        [libc::c_uchar; 5500];
    pub static _binary_resources_fonts_noto_NotoSansTagbanwa_Regular_otf_start:
        [libc::c_uchar; 5356];
    pub static _binary_resources_fonts_noto_NotoSansTaiLe_Regular_otf_start: [libc::c_uchar; 8616];
    pub static _binary_resources_fonts_noto_NotoSansTaiTham_Regular_otf_start:
        [libc::c_uchar; 76880];
    pub static _binary_resources_fonts_noto_NotoSansTaiViet_Regular_otf_start:
        [libc::c_uchar; 12280];
    pub static _binary_resources_fonts_noto_NotoSansTakri_Regular_otf_start: [libc::c_uchar; 17864];
    pub static _binary_resources_fonts_noto_NotoSansTangsa_Regular_otf_start:
        [libc::c_uchar; 16908];
    pub static _binary_resources_fonts_noto_NotoSansThaana_Regular_otf_start:
        [libc::c_uchar; 12392];
    pub static _binary_resources_fonts_noto_NotoSansTifinagh_Regular_otf_start:
        [libc::c_uchar; 24776];
    pub static _binary_resources_fonts_noto_NotoSansTirhuta_Regular_otf_start:
        [libc::c_uchar; 52432];
    pub static _binary_resources_fonts_noto_NotoSansUgaritic_Regular_otf_start:
        [libc::c_uchar; 5048];
    pub static _binary_resources_fonts_noto_NotoSansVai_Regular_otf_start: [libc::c_uchar; 24088];
    pub static _binary_resources_fonts_noto_NotoSansWancho_Regular_otf_start:
        [libc::c_uchar; 15140];
    pub static _binary_resources_fonts_noto_NotoSansWarangCiti_Regular_otf_start:
        [libc::c_uchar; 23484];
    pub static _binary_resources_fonts_noto_NotoSansYi_Regular_otf_start: [libc::c_uchar; 92164];
    pub static _binary_resources_fonts_noto_NotoSansZanabazarSquare_Regular_otf_start:
        [libc::c_uchar; 13804];
    pub static _binary_resources_fonts_noto_NotoSerif_Regular_otf_start: [libc::c_uchar; 289412];
    pub static _binary_resources_fonts_noto_NotoSerifAhom_Regular_otf_start: [libc::c_uchar; 14516];
    pub static _binary_resources_fonts_noto_NotoSerifArmenian_Regular_otf_start:
        [libc::c_uchar; 14160];
    pub static _binary_resources_fonts_noto_NotoSerifBalinese_Regular_otf_start:
        [libc::c_uchar; 32348];
    pub static _binary_resources_fonts_noto_NotoSerifBengali_Regular_otf_start:
        [libc::c_uchar; 101332];
    pub static _binary_resources_fonts_noto_NotoSerifDevanagari_Regular_otf_start:
        [libc::c_uchar; 169744];
    pub static _binary_resources_fonts_noto_NotoSerifDivesAkuru_Regular_otf_start:
        [libc::c_uchar; 27972];
    pub static _binary_resources_fonts_noto_NotoSerifDogra_Regular_otf_start:
        [libc::c_uchar; 19944];
    pub static _binary_resources_fonts_noto_NotoSerifEthiopic_Regular_otf_start:
        [libc::c_uchar; 113328];
    pub static _binary_resources_fonts_noto_NotoSerifGeorgian_Regular_otf_start:
        [libc::c_uchar; 31988];
    pub static _binary_resources_fonts_noto_NotoSerifGrantha_Regular_otf_start:
        [libc::c_uchar; 368396];
    pub static _binary_resources_fonts_noto_NotoSerifGujarati_Regular_otf_start:
        [libc::c_uchar; 64848];
    pub static _binary_resources_fonts_noto_NotoSerifGurmukhi_Regular_otf_start:
        [libc::c_uchar; 26992];
    pub static _binary_resources_fonts_noto_NotoSerifHebrew_Regular_otf_start:
        [libc::c_uchar; 15320];
    pub static _binary_resources_fonts_noto_NotoSerifKannada_Regular_otf_start:
        [libc::c_uchar; 89032];
    pub static _binary_resources_fonts_noto_NotoSerifKhitanSmallScript_Regular_otf_start:
        [libc::c_uchar; 508920];
    pub static _binary_resources_fonts_noto_NotoSerifKhmer_Regular_otf_start:
        [libc::c_uchar; 40436];
    pub static _binary_resources_fonts_noto_NotoSerifKhojki_Regular_otf_start:
        [libc::c_uchar; 60112];
    pub static _binary_resources_fonts_noto_NotoSerifLao_Regular_otf_start: [libc::c_uchar; 16196];
    pub static _binary_resources_fonts_noto_NotoSerifMakasar_Regular_otf_start:
        [libc::c_uchar; 5864];
    pub static _binary_resources_fonts_noto_NotoSerifMalayalam_Regular_otf_start:
        [libc::c_uchar; 45668];
    pub static _binary_resources_fonts_noto_NotoSerifMyanmar_Regular_otf_start:
        [libc::c_uchar; 127564];
    pub static _binary_resources_fonts_noto_NotoSerifNyiakengPuachueHmong_Regular_otf_start:
        [libc::c_uchar; 12208];
    pub static _binary_resources_fonts_noto_NotoSerifOldUyghur_Regular_otf_start:
        [libc::c_uchar; 15620];
    pub static _binary_resources_fonts_noto_NotoSerifOriya_Regular_otf_start:
        [libc::c_uchar; 105824];
    pub static _binary_resources_fonts_noto_NotoSerifSinhala_Regular_otf_start:
        [libc::c_uchar; 74924];
    pub static _binary_resources_fonts_noto_NotoSerifTamil_Regular_otf_start:
        [libc::c_uchar; 33752];
    pub static _binary_resources_fonts_noto_NotoSerifTelugu_Regular_otf_start:
        [libc::c_uchar; 82032];
    pub static _binary_resources_fonts_noto_NotoSerifThai_Regular_otf_start: [libc::c_uchar; 17556];
    pub static _binary_resources_fonts_noto_NotoSerifTibetan_Regular_otf_start:
        [libc::c_uchar; 334156];
    pub static _binary_resources_fonts_noto_NotoSerifToto_Regular_otf_start: [libc::c_uchar; 5732];
    pub static _binary_resources_fonts_noto_NotoSerifVithkuqi_Regular_otf_start:
        [libc::c_uchar; 42508];
    pub static _binary_resources_fonts_noto_NotoSerifYezidi_Regular_otf_start:
        [libc::c_uchar; 8664];
}

pub const SLIDER_VALUE: Style = MD_SIZE;

pub struct FontFamily {
    faces: Vec<FontFace>,
}

fn axis_distance(axis: Option<Axis>, requested: f32, fallback: f32) -> f32 {
    match axis {
        Some(axis) if requested < axis.min => axis.min - requested,
        Some(axis) if requested > axis.max => requested - axis.max,
        Some(_) => 0.0,
        None => (fallback - requested).abs(),
    }
}

fn style_distance(face: &FontFace, spec: FontSpec) -> f32 {
    let Some(axes) = face.variations else {
        return if face.italic == (spec.style != FontStyle::Normal) {
            0.0
        } else {
            1000.0
        };
    };
    let (ital, slnt) = match spec.style {
        FontStyle::Normal => (0.0, 0.0),
        FontStyle::Italic | FontStyle::Oblique => (1.0, -12.0),
    };
    let mut distance = 0.0;
    if let Some(axis) = axes.ital {
        distance += axis_distance(Some(axis), ital, 0.0);
    }
    if let Some(axis) = axes.slnt {
        distance += axis_distance(Some(axis), slnt, 0.0);
    }
    if axes.ital.is_none() && axes.slnt.is_none() {
        distance += if face.italic == (ital != 0.0) {
            0.0
        } else {
            1000.0
        };
    }
    distance
}

fn face_distance(face: &FontFace, spec: FontSpec) -> f32 {
    let axes = face.variations;
    let weight = axis_distance(
        axes.and_then(|a| a.wght),
        spec.weight.into(),
        face.weight.into(),
    );
    let width = axis_distance(
        axes.and_then(|a| a.wdth),
        spec.width.into(),
        face.width.into(),
    );
    style_distance(face, spec) + weight + width
}

pub struct FontFace {
    pub font: Font,
    pub italic: bool,
    pub weight: FontWeight,
    pub width: FontWidth,
    pub variations: Option<VariationAxes>,
}

impl FontFace {
    fn new(font: Font) -> Self {
        let variations = font.variation_axes();
        let italic = font.is_italic();
        let weight = font.weight();
        let width = font.width();
        Self {
            font,
            italic,
            weight,
            width,
            variations,
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub struct VariationAxes {
    pub opsz: Option<Axis>,
    pub wdth: Option<Axis>,
    pub wght: Option<Axis>,
    pub slnt: Option<Axis>,
    pub ital: Option<Axis>,
}

#[derive(Debug, Copy, Clone)]
pub struct Axis {
    pub min: f32,
    pub max: f32,
}

pub fn family_names<P: AsRef<Path>>(search_path: P) -> Result<BTreeSet<String>, Error> {
    if !search_path.as_ref().exists() {
        return Err(format_err!("the search path doesn't exist"));
    }

    let opener = FontOpener::new()?;
    let glob = GlobBuilder::new("**/*.[ot]t[fc]")
        .case_insensitive(true)
        .build()?
        .compile_matcher();

    let mut families = BTreeSet::new();

    for entry in WalkDir::new(search_path.as_ref())
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.is_hidden())
    {
        if entry.is_err() {
            continue;
        }
        let entry = entry.unwrap();
        let path = entry.path();
        if !glob.is_match(path) {
            continue;
        }
        let first = match opener.open_face(path, 0) {
            Ok(font) => font,
            Err(err) => {
                error!(
                    path = %path.display(),
                    error = %err,
                    "Can’t open font"
                );
                continue;
            }
        };
        let num_faces = first.num_faces();
        if let Some(family_name) = first.family_name() {
            families.insert(family_name.to_string());
        } else {
            warn!(
                path = %path.display(),
                face_index = 0,
                "Can’t get the family name"
            );
        }
        for face_index in 1..num_faces {
            let font = match opener.open_face(path, face_index) {
                Ok(font) => font,
                Err(err) => {
                    warn!(
                        path = %path.display(),
                        face_index,
                        error = %err,
                        "Can’t open font face"
                    );
                    continue;
                }
            };
            if let Some(family_name) = font.family_name() {
                families.insert(family_name.to_string());
            } else {
                warn!(
                    path = %path.display(),
                    face_index,
                    "Can’t get the family name"
                );
            }
        }
    }

    Ok(families)
}

/// Returns font family names from the user font directory and, when provided,
/// bundled fonts shipped with Cadmus.
///
/// Missing or unreadable paths are skipped.
pub(crate) fn installed_family_names(
    user_font_path: impl AsRef<Path>,
    bundled_font_path: Option<impl AsRef<Path>>,
) -> BTreeSet<String> {
    let mut families = family_names(user_font_path).unwrap_or_default();
    if let Some(path) = bundled_font_path {
        families.extend(family_names(path).unwrap_or_default());
    }
    families
}

impl FontFamily {
    pub fn select_mut(&mut self, spec: FontSpec) -> &mut FontFace {
        let index = self
            .faces
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| face_distance(a, spec).total_cmp(&face_distance(b, spec)))
            .map(|(index, _)| index)
            .unwrap();
        &mut self.faces[index]
    }

    pub fn configure(&mut self, spec: FontSpec, dpi: u16) -> &mut Font {
        let font = &mut self.select_mut(spec).font;
        font.configure(spec, dpi);
        font
    }

    /// Resolves `family_name` by searching `search_paths` in order.
    ///
    /// # Errors
    ///
    /// Returns an error when `search_paths` is empty or the family cannot be
    /// found in any path.
    pub fn from_name_in_paths(
        family_name: &str,
        search_paths: &[impl AsRef<Path>],
    ) -> Result<FontFamily, Error> {
        let mut last_err = None;
        for path in search_paths {
            match Self::from_name_in_directory(family_name, path.as_ref()) {
                Ok(family) => return Ok(family),
                Err(err) => last_err = Some(err),
            }
        }
        Err(last_err.unwrap_or_else(|| format_err!("no font search paths provided")))
    }

    pub fn from_name<P: AsRef<Path>>(
        family_name: &str,
        search_path: P,
    ) -> Result<FontFamily, Error> {
        Self::from_name_in_paths(family_name, &[search_path.as_ref()])
    }

    pub fn from_name_in_directory(
        family_name: &str,
        search_path: &Path,
    ) -> Result<FontFamily, Error> {
        let opener = FontOpener::new()?;
        let mut faces = Vec::new();
        for entry in WalkDir::new(search_path)
            .min_depth(1)
            .into_iter()
            .filter_entry(|e| !e.is_hidden())
        {
            if entry.is_err() {
                continue;
            }
            let entry = entry.unwrap();
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_font = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "ttf" | "otf" | "ttc" | "otc"
                    )
                });
            if !is_font {
                continue;
            }
            let first = match opener.open_face(path, 0) {
                Ok(font) => font,
                Err(err) => {
                    warn!(path = %path.display(), error = %err, "Can’t open font");
                    continue;
                }
            };
            let num_faces = first.num_faces();
            if first.family_name() == Some(family_name) {
                faces.push(FontFace::new(first));
            }
            for face_index in 1..num_faces {
                let font = match opener.open_face(path, face_index) {
                    Ok(font) => font,
                    Err(err) => {
                        warn!(
                            path = %path.display(),
                            face_index,
                            error = %err,
                            "Can’t open font face"
                        );
                        continue;
                    }
                };
                if font.family_name() == Some(family_name) {
                    faces.push(FontFace::new(font));
                }
            }
        }
        if faces.is_empty() {
            return Err(format_err!(
                "Font family '{}' was not found in '{}'",
                family_name,
                search_path.display()
            ));
        }
        Ok(FontFamily { faces })
    }
}

pub struct Fonts {
    pub sans_serif: FontFamily,
    pub serif: FontFamily,
    pub monospace: FontFamily,
    pub keyboard: Font,
    pub display: Font,
}

impl Fonts {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(root_dir, install_dir), level = tracing::Level::TRACE))]
    fn _load(root_dir: Option<PathBuf>, install_dir: &Path) -> Result<Fonts, Error> {
        let search_path = if let Some(root_dir) = root_dir {
            root_dir.join("fonts")
        } else {
            install_dir.join("fonts")
        };

        let opener = FontOpener::new()?;
        let fonts = Fonts {
            sans_serif: FontFamily::from_name("Noto Sans", &search_path)?,
            serif: FontFamily::from_name("Noto Serif", &search_path)?,
            monospace: FontFamily::from_name("SourceCodeVF", &search_path)?,
            keyboard: opener.open(search_path.join("VarelaRound-Regular.ttf").as_path())?,
            display: opener.open(search_path.join("Cormorant-Regular.ttf").as_path())?,
        };
        Ok(fonts)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(install_dir), level = tracing::Level::TRACE))]
    pub fn load(install_dir: &Path) -> Result<Fonts, Error> {
        Fonts::_load(None, install_dir)
    }

    pub fn load_from(root_dir: PathBuf) -> Result<Fonts, Error> {
        Fonts::_load(Some(root_dir), Path::new(""))
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Default)]
pub enum Family {
    #[default]
    SansSerif,
    Serif,
    Monospace,
    Keyboard,
    Display,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Default)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

#[derive(Debug, Copy, Clone)]
pub struct Style {
    family: Family,
    pub style: FontStyle,
    pub size: u32,
    pub weight: f32,
    pub width: f32,
}

impl Style {
    pub const fn new() -> Self {
        Self {
            family: Family::SansSerif,
            style: FontStyle::Normal,
            size: FONT_SIZES[1],
            weight: 400.0,
            width: 100.0,
        }
    }
    pub const fn with_size(mut self, size: u32) -> Self {
        self.size = size;
        self
    }
}

impl Default for Style {
    fn default() -> Self {
        Self::new()
    }
}

pub fn font_from_style<'a>(fonts: &'a mut Fonts, style: &Style, dpi: u16) -> &'a mut Font {
    let spec = FontSpec {
        size: style.size,
        style: style.style,
        weight: FontWeight(style.weight),
        width: FontWidth(style.width),
    };
    let font = match style.family {
        Family::SansSerif => &mut fonts.sans_serif.select_mut(spec).font,
        Family::Serif => &mut fonts.serif.select_mut(spec).font,
        Family::Monospace => &mut fonts.monospace.select_mut(spec).font,
        Family::Keyboard => &mut fonts.keyboard,
        Family::Display => &mut fonts.display,
    };
    font.configure(spec, dpi);
    font
}

#[inline]
unsafe fn font_data_from_script(script: HbScript) -> &'static [libc::c_uchar] {
    unsafe {
        // Extracted from mupdf in source/fitz/noto.c
        #[cfg(any(not(target_os = "linux"), target_arch = "arm"))]
        match script {
            HB_SCRIPT_HANGUL | HB_SCRIPT_HIRAGANA | HB_SCRIPT_KATAKANA | HB_SCRIPT_BOPOMOFO
            | HB_SCRIPT_HAN => &_binary_DroidSansFallback_ttf,

            HB_SCRIPT_ARABIC => &_binary_NotoNaskhArabic_Regular_otf,
            HB_SCRIPT_SYRIAC => &_binary_NotoSansSyriac_Regular_otf,
            HB_SCRIPT_MEROITIC_CURSIVE | HB_SCRIPT_MEROITIC_HIEROGLYPHS => {
                &_binary_NotoSansMeroitic_Regular_otf
            }

            HB_SCRIPT_ADLAM => &_binary_NotoSansAdlam_Regular_otf,
            HB_SCRIPT_AHOM => &_binary_NotoSerifAhom_Regular_otf,
            HB_SCRIPT_ANATOLIAN_HIEROGLYPHS => &_binary_NotoSansAnatolianHieroglyphs_Regular_otf,
            HB_SCRIPT_ARMENIAN => &_binary_NotoSerifArmenian_Regular_otf,
            HB_SCRIPT_AVESTAN => &_binary_NotoSansAvestan_Regular_otf,
            HB_SCRIPT_BALINESE => &_binary_NotoSerifBalinese_Regular_otf,
            HB_SCRIPT_BAMUM => &_binary_NotoSansBamum_Regular_otf,
            HB_SCRIPT_BASSA_VAH => &_binary_NotoSansBassaVah_Regular_otf,
            HB_SCRIPT_BATAK => &_binary_NotoSansBatak_Regular_otf,
            HB_SCRIPT_BENGALI => &_binary_NotoSerifBengali_Regular_otf,
            HB_SCRIPT_BHAIKSUKI => &_binary_NotoSansBhaiksuki_Regular_otf,
            HB_SCRIPT_BRAHMI => &_binary_NotoSansBrahmi_Regular_otf,
            HB_SCRIPT_BUGINESE => &_binary_NotoSansBuginese_Regular_otf,
            HB_SCRIPT_BUHID => &_binary_NotoSansBuhid_Regular_otf,
            HB_SCRIPT_CANADIAN_SYLLABICS => &_binary_NotoSansCanadianAboriginal_Regular_otf,
            HB_SCRIPT_CARIAN => &_binary_NotoSansCarian_Regular_otf,
            HB_SCRIPT_CAUCASIAN_ALBANIAN => &_binary_NotoSansCaucasianAlbanian_Regular_otf,
            HB_SCRIPT_CHAKMA => &_binary_NotoSansChakma_Regular_otf,
            HB_SCRIPT_CHAM => &_binary_NotoSansCham_Regular_otf,
            HB_SCRIPT_CHEROKEE => &_binary_NotoSansCherokee_Regular_otf,
            HB_SCRIPT_CHORASMIAN => &_binary_NotoSansChorasmian_Regular_otf,
            HB_SCRIPT_COPTIC => &_binary_NotoSansCoptic_Regular_otf,
            HB_SCRIPT_CUNEIFORM => &_binary_NotoSansCuneiform_Regular_otf,
            HB_SCRIPT_CYPRIOT => &_binary_NotoSansCypriot_Regular_otf,
            HB_SCRIPT_CYPRO_MINOAN => &_binary_NotoSansCyproMinoan_Regular_otf,
            HB_SCRIPT_DESERET => &_binary_NotoSansDeseret_Regular_otf,
            HB_SCRIPT_DEVANAGARI => &_binary_NotoSerifDevanagari_Regular_otf,
            HB_SCRIPT_DIVES_AKURU => &_binary_NotoSerifDivesAkuru_Regular_otf,
            HB_SCRIPT_DOGRA => &_binary_NotoSerifDogra_Regular_otf,
            HB_SCRIPT_DUPLOYAN => &_binary_NotoSansDuployan_Regular_otf,
            HB_SCRIPT_EGYPTIAN_HIEROGLYPHS => &_binary_NotoSansEgyptianHieroglyphs_Regular_otf,
            HB_SCRIPT_ELBASAN => &_binary_NotoSansElbasan_Regular_otf,
            HB_SCRIPT_ELYMAIC => &_binary_NotoSansElymaic_Regular_otf,
            HB_SCRIPT_ETHIOPIC => &_binary_NotoSerifEthiopic_Regular_otf,
            HB_SCRIPT_GEORGIAN => &_binary_NotoSerifGeorgian_Regular_otf,
            HB_SCRIPT_GLAGOLITIC => &_binary_NotoSansGlagolitic_Regular_otf,
            HB_SCRIPT_GOTHIC => &_binary_NotoSansGothic_Regular_otf,
            HB_SCRIPT_GRANTHA => &_binary_NotoSerifGrantha_Regular_otf,
            HB_SCRIPT_GUJARATI => &_binary_NotoSerifGujarati_Regular_otf,
            HB_SCRIPT_GUNJALA_GONDI => &_binary_NotoSansGunjalaGondi_Regular_otf,
            HB_SCRIPT_GURMUKHI => &_binary_NotoSerifGurmukhi_Regular_otf,
            HB_SCRIPT_HANIFI_ROHINGYA => &_binary_NotoSansHanifiRohingya_Regular_otf,
            HB_SCRIPT_HANUNOO => &_binary_NotoSansHanunoo_Regular_otf,
            HB_SCRIPT_HATRAN => &_binary_NotoSansHatran_Regular_otf,
            HB_SCRIPT_HEBREW => &_binary_NotoSerifHebrew_Regular_otf,
            HB_SCRIPT_IMPERIAL_ARAMAIC => &_binary_NotoSansImperialAramaic_Regular_otf,
            HB_SCRIPT_INSCRIPTIONAL_PAHLAVI => &_binary_NotoSansInscriptionalPahlavi_Regular_otf,
            HB_SCRIPT_INSCRIPTIONAL_PARTHIAN => &_binary_NotoSansInscriptionalParthian_Regular_otf,
            HB_SCRIPT_JAVANESE => &_binary_NotoSansJavanese_Regular_otf,
            HB_SCRIPT_KAITHI => &_binary_NotoSansKaithi_Regular_otf,
            HB_SCRIPT_KANNADA => &_binary_NotoSerifKannada_Regular_otf,
            HB_SCRIPT_KAWI => &_binary_NotoSansKawi_Regular_otf,
            HB_SCRIPT_KAYAH_LI => &_binary_NotoSansKayahLi_Regular_otf,
            HB_SCRIPT_KHAROSHTHI => &_binary_NotoSansKharoshthi_Regular_otf,
            HB_SCRIPT_KHITAN_SMALL_SCRIPT => &_binary_NotoSerifKhitanSmallScript_Regular_otf,
            HB_SCRIPT_KHMER => &_binary_NotoSerifKhmer_Regular_otf,
            HB_SCRIPT_KHOJKI => &_binary_NotoSerifKhojki_Regular_otf,
            HB_SCRIPT_KHUDAWADI => &_binary_NotoSansKhudawadi_Regular_otf,
            HB_SCRIPT_LAO => &_binary_NotoSerifLao_Regular_otf,
            HB_SCRIPT_LEPCHA => &_binary_NotoSansLepcha_Regular_otf,
            HB_SCRIPT_LIMBU => &_binary_NotoSansLimbu_Regular_otf,
            HB_SCRIPT_LINEAR_A => &_binary_NotoSansLinearA_Regular_otf,
            HB_SCRIPT_LINEAR_B => &_binary_NotoSansLinearB_Regular_otf,
            HB_SCRIPT_LISU => &_binary_NotoSansLisu_Regular_otf,
            HB_SCRIPT_LYCIAN => &_binary_NotoSansLycian_Regular_otf,
            HB_SCRIPT_LYDIAN => &_binary_NotoSansLydian_Regular_otf,
            HB_SCRIPT_MAHAJANI => &_binary_NotoSansMahajani_Regular_otf,
            HB_SCRIPT_MAKASAR => &_binary_NotoSerifMakasar_Regular_otf,
            HB_SCRIPT_MALAYALAM => &_binary_NotoSerifMalayalam_Regular_otf,
            HB_SCRIPT_MANDAIC => &_binary_NotoSansMandaic_Regular_otf,
            HB_SCRIPT_MANICHAEAN => &_binary_NotoSansManichaean_Regular_otf,
            HB_SCRIPT_MARCHEN => &_binary_NotoSansMarchen_Regular_otf,
            HB_SCRIPT_MASARAM_GONDI => &_binary_NotoSansMasaramGondi_Regular_otf,
            HB_SCRIPT_MEDEFAIDRIN => &_binary_NotoSansMedefaidrin_Regular_otf,
            HB_SCRIPT_MEETEI_MAYEK => &_binary_NotoSansMeeteiMayek_Regular_otf,
            HB_SCRIPT_MENDE_KIKAKUI => &_binary_NotoSansMendeKikakui_Regular_otf,
            HB_SCRIPT_MIAO => &_binary_NotoSansMiao_Regular_otf,
            HB_SCRIPT_MODI => &_binary_NotoSansModi_Regular_otf,
            HB_SCRIPT_MONGOLIAN => &_binary_NotoSansMongolian_Regular_otf,
            HB_SCRIPT_MRO => &_binary_NotoSansMro_Regular_otf,
            HB_SCRIPT_MULTANI => &_binary_NotoSansMultani_Regular_otf,
            HB_SCRIPT_MYANMAR => &_binary_NotoSerifMyanmar_Regular_otf,
            HB_SCRIPT_NABATAEAN => &_binary_NotoSansNabataean_Regular_otf,
            HB_SCRIPT_NAG_MUNDARI => &_binary_NotoSansNagMundari_Regular_otf,
            HB_SCRIPT_NANDINAGARI => &_binary_NotoSansNandinagari_Regular_otf,
            HB_SCRIPT_NEWA => &_binary_NotoSansNewa_Regular_otf,
            HB_SCRIPT_NEW_TAI_LUE => &_binary_NotoSansNewTaiLue_Regular_otf,
            HB_SCRIPT_NKO => &_binary_NotoSansNKo_Regular_otf,
            HB_SCRIPT_NUSHU => &_binary_NotoSansNushu_Regular_otf,
            HB_SCRIPT_NYIAKENG_PUACHUE_HMONG => &_binary_NotoSerifNyiakengPuachueHmong_Regular_otf,
            HB_SCRIPT_OGHAM => &_binary_NotoSansOgham_Regular_otf,
            HB_SCRIPT_OLD_HUNGARIAN => &_binary_NotoSansOldHungarian_Regular_otf,
            HB_SCRIPT_OLD_ITALIC => &_binary_NotoSansOldItalic_Regular_otf,
            HB_SCRIPT_OLD_NORTH_ARABIAN => &_binary_NotoSansOldNorthArabian_Regular_otf,
            HB_SCRIPT_OLD_PERMIC => &_binary_NotoSansOldPermic_Regular_otf,
            HB_SCRIPT_OLD_PERSIAN => &_binary_NotoSansOldPersian_Regular_otf,
            HB_SCRIPT_OLD_SOGDIAN => &_binary_NotoSansOldSogdian_Regular_otf,
            HB_SCRIPT_OLD_SOUTH_ARABIAN => &_binary_NotoSansOldSouthArabian_Regular_otf,
            HB_SCRIPT_OLD_TURKIC => &_binary_NotoSansOldTurkic_Regular_otf,
            HB_SCRIPT_OLD_UYGHUR => &_binary_NotoSerifOldUyghur_Regular_otf,
            HB_SCRIPT_OL_CHIKI => &_binary_NotoSansOlChiki_Regular_otf,
            HB_SCRIPT_ORIYA => &_binary_NotoSerifOriya_Regular_otf,
            HB_SCRIPT_OSAGE => &_binary_NotoSansOsage_Regular_otf,
            HB_SCRIPT_OSMANYA => &_binary_NotoSansOsmanya_Regular_otf,
            HB_SCRIPT_PAHAWH_HMONG => &_binary_NotoSansPahawhHmong_Regular_otf,
            HB_SCRIPT_PALMYRENE => &_binary_NotoSansPalmyrene_Regular_otf,
            HB_SCRIPT_PAU_CIN_HAU => &_binary_NotoSansPauCinHau_Regular_otf,
            HB_SCRIPT_PHAGS_PA => &_binary_NotoSansPhagsPa_Regular_otf,
            HB_SCRIPT_PHOENICIAN => &_binary_NotoSansPhoenician_Regular_otf,
            HB_SCRIPT_PSALTER_PAHLAVI => &_binary_NotoSansPsalterPahlavi_Regular_otf,
            HB_SCRIPT_REJANG => &_binary_NotoSansRejang_Regular_otf,
            HB_SCRIPT_RUNIC => &_binary_NotoSansRunic_Regular_otf,
            HB_SCRIPT_SAMARITAN => &_binary_NotoSansSamaritan_Regular_otf,
            HB_SCRIPT_SAURASHTRA => &_binary_NotoSansSaurashtra_Regular_otf,
            HB_SCRIPT_SHARADA => &_binary_NotoSansSharada_Regular_otf,
            HB_SCRIPT_SHAVIAN => &_binary_NotoSansShavian_Regular_otf,
            HB_SCRIPT_SIDDHAM => &_binary_NotoSansSiddham_Regular_otf,
            HB_SCRIPT_SIGNWRITING => &_binary_NotoSansSignWriting_Regular_otf,
            HB_SCRIPT_SINHALA => &_binary_NotoSerifSinhala_Regular_otf,
            HB_SCRIPT_SOGDIAN => &_binary_NotoSansSogdian_Regular_otf,
            HB_SCRIPT_SORA_SOMPENG => &_binary_NotoSansSoraSompeng_Regular_otf,
            HB_SCRIPT_SOYOMBO => &_binary_NotoSansSoyombo_Regular_otf,
            HB_SCRIPT_SUNDANESE => &_binary_NotoSansSundanese_Regular_otf,
            HB_SCRIPT_SYLOTI_NAGRI => &_binary_NotoSansSylotiNagri_Regular_otf,
            HB_SCRIPT_TAGALOG => &_binary_NotoSansTagalog_Regular_otf,
            HB_SCRIPT_TAGBANWA => &_binary_NotoSansTagbanwa_Regular_otf,
            HB_SCRIPT_TAI_LE => &_binary_NotoSansTaiLe_Regular_otf,
            HB_SCRIPT_TAI_THAM => &_binary_NotoSansTaiTham_Regular_otf,
            HB_SCRIPT_TAI_VIET => &_binary_NotoSansTaiViet_Regular_otf,
            HB_SCRIPT_TAKRI => &_binary_NotoSansTakri_Regular_otf,
            HB_SCRIPT_TAMIL => &_binary_NotoSerifTamil_Regular_otf,
            HB_SCRIPT_TANGSA => &_binary_NotoSansTangsa_Regular_otf,
            HB_SCRIPT_TELUGU => &_binary_NotoSerifTelugu_Regular_otf,
            HB_SCRIPT_THAANA => &_binary_NotoSansThaana_Regular_otf,
            HB_SCRIPT_THAI => &_binary_NotoSerifThai_Regular_otf,
            HB_SCRIPT_TIBETAN => &_binary_NotoSerifTibetan_Regular_otf,
            HB_SCRIPT_TIFINAGH => &_binary_NotoSansTifinagh_Regular_otf,
            HB_SCRIPT_TIRHUTA => &_binary_NotoSansTirhuta_Regular_otf,
            HB_SCRIPT_TOTO => &_binary_NotoSerifToto_Regular_otf,
            HB_SCRIPT_UGARITIC => &_binary_NotoSansUgaritic_Regular_otf,
            HB_SCRIPT_VAI => &_binary_NotoSansVai_Regular_otf,
            HB_SCRIPT_VITHKUQI => &_binary_NotoSerifVithkuqi_Regular_otf,
            HB_SCRIPT_WANCHO => &_binary_NotoSansWancho_Regular_otf,
            HB_SCRIPT_WARANG_CITI => &_binary_NotoSansWarangCiti_Regular_otf,
            HB_SCRIPT_YEZIDI => &_binary_NotoSerifYezidi_Regular_otf,
            HB_SCRIPT_YI => &_binary_NotoSansYi_Regular_otf,
            HB_SCRIPT_ZANABAZAR_SQUARE => &_binary_NotoSansZanabazarSquare_Regular_otf,

            HB_SYMBOL_MATHS => &_binary_NotoSansMath_Regular_otf,
            HB_SYMBOL_MUSIC => &_binary_NotoMusic_Regular_otf,
            HB_SYMBOL_MISC_ONE => &_binary_NotoSansSymbols_Regular_otf,
            HB_SCRIPT_BRAILLE | HB_SYMBOL_MISC_TWO => &_binary_NotoSansSymbols2_Regular_otf,
            HB_SYMBOL_EMOJI => &_binary_NotoEmoji_Regular_ttf,

            _ => &_binary_DroidSansFallback_ttf,
        }

        #[cfg(all(target_os = "linux", not(target_arch = "arm")))]
        match script {
            HB_SCRIPT_HANGUL | HB_SCRIPT_HIRAGANA | HB_SCRIPT_KATAKANA | HB_SCRIPT_BOPOMOFO
            | HB_SCRIPT_HAN => &_binary_resources_fonts_droid_DroidSansFallback_ttf_start,

            HB_SCRIPT_ARABIC => &_binary_resources_fonts_noto_NotoNaskhArabic_Regular_otf_start,
            HB_SCRIPT_SYRIAC => &_binary_resources_fonts_noto_NotoSansSyriac_Regular_otf_start,
            HB_SCRIPT_MEROITIC_CURSIVE | HB_SCRIPT_MEROITIC_HIEROGLYPHS => {
                &_binary_resources_fonts_noto_NotoSansMeroitic_Regular_otf_start
            }

            HB_SCRIPT_ADLAM => &_binary_resources_fonts_noto_NotoSansAdlam_Regular_otf_start,
            HB_SCRIPT_AHOM => &_binary_resources_fonts_noto_NotoSerifAhom_Regular_otf_start,
            HB_SCRIPT_ANATOLIAN_HIEROGLYPHS => {
                &_binary_resources_fonts_noto_NotoSansAnatolianHieroglyphs_Regular_otf_start
            }
            HB_SCRIPT_ARMENIAN => &_binary_resources_fonts_noto_NotoSerifArmenian_Regular_otf_start,
            HB_SCRIPT_AVESTAN => &_binary_resources_fonts_noto_NotoSansAvestan_Regular_otf_start,
            HB_SCRIPT_BALINESE => &_binary_resources_fonts_noto_NotoSerifBalinese_Regular_otf_start,
            HB_SCRIPT_BAMUM => &_binary_resources_fonts_noto_NotoSansBamum_Regular_otf_start,
            HB_SCRIPT_BASSA_VAH => &_binary_resources_fonts_noto_NotoSansBassaVah_Regular_otf_start,
            HB_SCRIPT_BATAK => &_binary_resources_fonts_noto_NotoSansBatak_Regular_otf_start,
            HB_SCRIPT_BENGALI => &_binary_resources_fonts_noto_NotoSerifBengali_Regular_otf_start,
            HB_SCRIPT_BHAIKSUKI => {
                &_binary_resources_fonts_noto_NotoSansBhaiksuki_Regular_otf_start
            }
            HB_SCRIPT_BRAHMI => &_binary_resources_fonts_noto_NotoSansBrahmi_Regular_otf_start,
            HB_SCRIPT_BUGINESE => &_binary_resources_fonts_noto_NotoSansBuginese_Regular_otf_start,
            HB_SCRIPT_BUHID => &_binary_resources_fonts_noto_NotoSansBuhid_Regular_otf_start,
            HB_SCRIPT_CANADIAN_SYLLABICS => {
                &_binary_resources_fonts_noto_NotoSansCanadianAboriginal_Regular_otf_start
            }
            HB_SCRIPT_CARIAN => &_binary_resources_fonts_noto_NotoSansCarian_Regular_otf_start,
            HB_SCRIPT_CAUCASIAN_ALBANIAN => {
                &_binary_resources_fonts_noto_NotoSansCaucasianAlbanian_Regular_otf_start
            }
            HB_SCRIPT_CHAKMA => &_binary_resources_fonts_noto_NotoSansChakma_Regular_otf_start,
            HB_SCRIPT_CHAM => &_binary_resources_fonts_noto_NotoSansCham_Regular_otf_start,
            HB_SCRIPT_CHEROKEE => &_binary_resources_fonts_noto_NotoSansCherokee_Regular_otf_start,
            HB_SCRIPT_CHORASMIAN => {
                &_binary_resources_fonts_noto_NotoSansChorasmian_Regular_otf_start
            }
            HB_SCRIPT_COPTIC => &_binary_resources_fonts_noto_NotoSansCoptic_Regular_otf_start,
            HB_SCRIPT_CUNEIFORM => {
                &_binary_resources_fonts_noto_NotoSansCuneiform_Regular_otf_start
            }
            HB_SCRIPT_CYPRIOT => &_binary_resources_fonts_noto_NotoSansCypriot_Regular_otf_start,
            HB_SCRIPT_CYPRO_MINOAN => {
                &_binary_resources_fonts_noto_NotoSansCyproMinoan_Regular_otf_start
            }
            HB_SCRIPT_DESERET => &_binary_resources_fonts_noto_NotoSansDeseret_Regular_otf_start,
            HB_SCRIPT_DEVANAGARI => {
                &_binary_resources_fonts_noto_NotoSerifDevanagari_Regular_otf_start
            }
            HB_SCRIPT_DIVES_AKURU => {
                &_binary_resources_fonts_noto_NotoSerifDivesAkuru_Regular_otf_start
            }
            HB_SCRIPT_DOGRA => &_binary_resources_fonts_noto_NotoSerifDogra_Regular_otf_start,
            HB_SCRIPT_DUPLOYAN => &_binary_resources_fonts_noto_NotoSansDuployan_Regular_otf_start,
            HB_SCRIPT_EGYPTIAN_HIEROGLYPHS => {
                &_binary_resources_fonts_noto_NotoSansEgyptianHieroglyphs_Regular_otf_start
            }
            HB_SCRIPT_ELBASAN => &_binary_resources_fonts_noto_NotoSansElbasan_Regular_otf_start,
            HB_SCRIPT_ELYMAIC => &_binary_resources_fonts_noto_NotoSansElymaic_Regular_otf_start,
            HB_SCRIPT_ETHIOPIC => &_binary_resources_fonts_noto_NotoSerifEthiopic_Regular_otf_start,
            HB_SCRIPT_GEORGIAN => &_binary_resources_fonts_noto_NotoSerifGeorgian_Regular_otf_start,
            HB_SCRIPT_GLAGOLITIC => {
                &_binary_resources_fonts_noto_NotoSansGlagolitic_Regular_otf_start
            }
            HB_SCRIPT_GOTHIC => &_binary_resources_fonts_noto_NotoSansGothic_Regular_otf_start,
            HB_SCRIPT_GRANTHA => &_binary_resources_fonts_noto_NotoSerifGrantha_Regular_otf_start,
            HB_SCRIPT_GUJARATI => &_binary_resources_fonts_noto_NotoSerifGujarati_Regular_otf_start,
            HB_SCRIPT_GUNJALA_GONDI => {
                &_binary_resources_fonts_noto_NotoSansGunjalaGondi_Regular_otf_start
            }
            HB_SCRIPT_GURMUKHI => &_binary_resources_fonts_noto_NotoSerifGurmukhi_Regular_otf_start,
            HB_SCRIPT_HANIFI_ROHINGYA => {
                &_binary_resources_fonts_noto_NotoSansHanifiRohingya_Regular_otf_start
            }
            HB_SCRIPT_HANUNOO => &_binary_resources_fonts_noto_NotoSansHanunoo_Regular_otf_start,
            HB_SCRIPT_HATRAN => &_binary_resources_fonts_noto_NotoSansHatran_Regular_otf_start,
            HB_SCRIPT_HEBREW => &_binary_resources_fonts_noto_NotoSerifHebrew_Regular_otf_start,
            HB_SCRIPT_IMPERIAL_ARAMAIC => {
                &_binary_resources_fonts_noto_NotoSansImperialAramaic_Regular_otf_start
            }
            HB_SCRIPT_INSCRIPTIONAL_PAHLAVI => {
                &_binary_resources_fonts_noto_NotoSansInscriptionalPahlavi_Regular_otf_start
            }
            HB_SCRIPT_INSCRIPTIONAL_PARTHIAN => {
                &_binary_resources_fonts_noto_NotoSansInscriptionalParthian_Regular_otf_start
            }
            HB_SCRIPT_JAVANESE => &_binary_resources_fonts_noto_NotoSansJavanese_Regular_otf_start,
            HB_SCRIPT_KAITHI => &_binary_resources_fonts_noto_NotoSansKaithi_Regular_otf_start,
            HB_SCRIPT_KANNADA => &_binary_resources_fonts_noto_NotoSerifKannada_Regular_otf_start,
            HB_SCRIPT_KAWI => &_binary_resources_fonts_noto_NotoSansKawi_Regular_otf_start,
            HB_SCRIPT_KAYAH_LI => &_binary_resources_fonts_noto_NotoSansKayahLi_Regular_otf_start,
            HB_SCRIPT_KHAROSHTHI => {
                &_binary_resources_fonts_noto_NotoSansKharoshthi_Regular_otf_start
            }
            HB_SCRIPT_KHITAN_SMALL_SCRIPT => {
                &_binary_resources_fonts_noto_NotoSerifKhitanSmallScript_Regular_otf_start
            }
            HB_SCRIPT_KHMER => &_binary_resources_fonts_noto_NotoSerifKhmer_Regular_otf_start,
            HB_SCRIPT_KHOJKI => &_binary_resources_fonts_noto_NotoSerifKhojki_Regular_otf_start,
            HB_SCRIPT_KHUDAWADI => {
                &_binary_resources_fonts_noto_NotoSansKhudawadi_Regular_otf_start
            }
            HB_SCRIPT_LAO => &_binary_resources_fonts_noto_NotoSerifLao_Regular_otf_start,
            HB_SCRIPT_LEPCHA => &_binary_resources_fonts_noto_NotoSansLepcha_Regular_otf_start,
            HB_SCRIPT_LIMBU => &_binary_resources_fonts_noto_NotoSansLimbu_Regular_otf_start,
            HB_SCRIPT_LINEAR_A => &_binary_resources_fonts_noto_NotoSansLinearA_Regular_otf_start,
            HB_SCRIPT_LINEAR_B => &_binary_resources_fonts_noto_NotoSansLinearB_Regular_otf_start,
            HB_SCRIPT_LISU => &_binary_resources_fonts_noto_NotoSansLisu_Regular_otf_start,
            HB_SCRIPT_LYCIAN => &_binary_resources_fonts_noto_NotoSansLycian_Regular_otf_start,
            HB_SCRIPT_LYDIAN => &_binary_resources_fonts_noto_NotoSansLydian_Regular_otf_start,
            HB_SCRIPT_MAHAJANI => &_binary_resources_fonts_noto_NotoSansMahajani_Regular_otf_start,
            HB_SCRIPT_MAKASAR => &_binary_resources_fonts_noto_NotoSerifMakasar_Regular_otf_start,
            HB_SCRIPT_MALAYALAM => {
                &_binary_resources_fonts_noto_NotoSerifMalayalam_Regular_otf_start
            }
            HB_SCRIPT_MANDAIC => &_binary_resources_fonts_noto_NotoSansMandaic_Regular_otf_start,
            HB_SCRIPT_MANICHAEAN => {
                &_binary_resources_fonts_noto_NotoSansManichaean_Regular_otf_start
            }
            HB_SCRIPT_MARCHEN => &_binary_resources_fonts_noto_NotoSansMarchen_Regular_otf_start,
            HB_SCRIPT_MASARAM_GONDI => {
                &_binary_resources_fonts_noto_NotoSansMasaramGondi_Regular_otf_start
            }
            HB_SCRIPT_MEDEFAIDRIN => {
                &_binary_resources_fonts_noto_NotoSansMedefaidrin_Regular_otf_start
            }
            HB_SCRIPT_MEETEI_MAYEK => {
                &_binary_resources_fonts_noto_NotoSansMeeteiMayek_Regular_otf_start
            }
            HB_SCRIPT_MENDE_KIKAKUI => {
                &_binary_resources_fonts_noto_NotoSansMendeKikakui_Regular_otf_start
            }
            HB_SCRIPT_MIAO => &_binary_resources_fonts_noto_NotoSansMiao_Regular_otf_start,
            HB_SCRIPT_MODI => &_binary_resources_fonts_noto_NotoSansModi_Regular_otf_start,
            HB_SCRIPT_MONGOLIAN => {
                &_binary_resources_fonts_noto_NotoSansMongolian_Regular_otf_start
            }
            HB_SCRIPT_MRO => &_binary_resources_fonts_noto_NotoSansMro_Regular_otf_start,
            HB_SCRIPT_MULTANI => &_binary_resources_fonts_noto_NotoSansMultani_Regular_otf_start,
            HB_SCRIPT_MYANMAR => &_binary_resources_fonts_noto_NotoSerifMyanmar_Regular_otf_start,
            HB_SCRIPT_NABATAEAN => {
                &_binary_resources_fonts_noto_NotoSansNabataean_Regular_otf_start
            }
            HB_SCRIPT_NAG_MUNDARI => {
                &_binary_resources_fonts_noto_NotoSansNagMundari_Regular_otf_start
            }
            HB_SCRIPT_NANDINAGARI => {
                &_binary_resources_fonts_noto_NotoSansNandinagari_Regular_otf_start
            }
            HB_SCRIPT_NEWA => &_binary_resources_fonts_noto_NotoSansNewa_Regular_otf_start,
            HB_SCRIPT_NEW_TAI_LUE => {
                &_binary_resources_fonts_noto_NotoSansNewTaiLue_Regular_otf_start
            }
            HB_SCRIPT_NKO => &_binary_resources_fonts_noto_NotoSansNKo_Regular_otf_start,
            HB_SCRIPT_NUSHU => &_binary_resources_fonts_noto_NotoSansNushu_Regular_otf_start,
            HB_SCRIPT_NYIAKENG_PUACHUE_HMONG => {
                &_binary_resources_fonts_noto_NotoSerifNyiakengPuachueHmong_Regular_otf_start
            }
            HB_SCRIPT_OGHAM => &_binary_resources_fonts_noto_NotoSansOgham_Regular_otf_start,
            HB_SCRIPT_OLD_HUNGARIAN => {
                &_binary_resources_fonts_noto_NotoSansOldHungarian_Regular_otf_start
            }
            HB_SCRIPT_OLD_ITALIC => {
                &_binary_resources_fonts_noto_NotoSansOldItalic_Regular_otf_start
            }
            HB_SCRIPT_OLD_NORTH_ARABIAN => {
                &_binary_resources_fonts_noto_NotoSansOldNorthArabian_Regular_otf_start
            }
            HB_SCRIPT_OLD_PERMIC => {
                &_binary_resources_fonts_noto_NotoSansOldPermic_Regular_otf_start
            }
            HB_SCRIPT_OLD_PERSIAN => {
                &_binary_resources_fonts_noto_NotoSansOldPersian_Regular_otf_start
            }
            HB_SCRIPT_OLD_SOGDIAN => {
                &_binary_resources_fonts_noto_NotoSansOldSogdian_Regular_otf_start
            }
            HB_SCRIPT_OLD_SOUTH_ARABIAN => {
                &_binary_resources_fonts_noto_NotoSansOldSouthArabian_Regular_otf_start
            }
            HB_SCRIPT_OLD_TURKIC => {
                &_binary_resources_fonts_noto_NotoSansOldTurkic_Regular_otf_start
            }
            HB_SCRIPT_OLD_UYGHUR => {
                &_binary_resources_fonts_noto_NotoSerifOldUyghur_Regular_otf_start
            }
            HB_SCRIPT_OL_CHIKI => &_binary_resources_fonts_noto_NotoSansOlChiki_Regular_otf_start,
            HB_SCRIPT_ORIYA => &_binary_resources_fonts_noto_NotoSerifOriya_Regular_otf_start,
            HB_SCRIPT_OSAGE => &_binary_resources_fonts_noto_NotoSansOsage_Regular_otf_start,
            HB_SCRIPT_OSMANYA => &_binary_resources_fonts_noto_NotoSansOsmanya_Regular_otf_start,
            HB_SCRIPT_PAHAWH_HMONG => {
                &_binary_resources_fonts_noto_NotoSansPahawhHmong_Regular_otf_start
            }
            HB_SCRIPT_PALMYRENE => {
                &_binary_resources_fonts_noto_NotoSansPalmyrene_Regular_otf_start
            }
            HB_SCRIPT_PAU_CIN_HAU => {
                &_binary_resources_fonts_noto_NotoSansPauCinHau_Regular_otf_start
            }
            HB_SCRIPT_PHAGS_PA => &_binary_resources_fonts_noto_NotoSansPhagsPa_Regular_otf_start,
            HB_SCRIPT_PHOENICIAN => {
                &_binary_resources_fonts_noto_NotoSansPhoenician_Regular_otf_start
            }
            HB_SCRIPT_PSALTER_PAHLAVI => {
                &_binary_resources_fonts_noto_NotoSansPsalterPahlavi_Regular_otf_start
            }
            HB_SCRIPT_REJANG => &_binary_resources_fonts_noto_NotoSansRejang_Regular_otf_start,
            HB_SCRIPT_RUNIC => &_binary_resources_fonts_noto_NotoSansRunic_Regular_otf_start,
            HB_SCRIPT_SAMARITAN => {
                &_binary_resources_fonts_noto_NotoSansSamaritan_Regular_otf_start
            }
            HB_SCRIPT_SAURASHTRA => {
                &_binary_resources_fonts_noto_NotoSansSaurashtra_Regular_otf_start
            }
            HB_SCRIPT_SHARADA => &_binary_resources_fonts_noto_NotoSansSharada_Regular_otf_start,
            HB_SCRIPT_SHAVIAN => &_binary_resources_fonts_noto_NotoSansShavian_Regular_otf_start,
            HB_SCRIPT_SIDDHAM => &_binary_resources_fonts_noto_NotoSansSiddham_Regular_otf_start,
            HB_SCRIPT_SIGNWRITING => {
                &_binary_resources_fonts_noto_NotoSansSignWriting_Regular_otf_start
            }
            HB_SCRIPT_SINHALA => &_binary_resources_fonts_noto_NotoSerifSinhala_Regular_otf_start,
            HB_SCRIPT_SOGDIAN => &_binary_resources_fonts_noto_NotoSansSogdian_Regular_otf_start,
            HB_SCRIPT_SORA_SOMPENG => {
                &_binary_resources_fonts_noto_NotoSansSoraSompeng_Regular_otf_start
            }
            HB_SCRIPT_SOYOMBO => &_binary_resources_fonts_noto_NotoSansSoyombo_Regular_otf_start,
            HB_SCRIPT_SUNDANESE => {
                &_binary_resources_fonts_noto_NotoSansSundanese_Regular_otf_start
            }
            HB_SCRIPT_SYLOTI_NAGRI => {
                &_binary_resources_fonts_noto_NotoSansSylotiNagri_Regular_otf_start
            }
            HB_SCRIPT_TAGALOG => &_binary_resources_fonts_noto_NotoSansTagalog_Regular_otf_start,
            HB_SCRIPT_TAGBANWA => &_binary_resources_fonts_noto_NotoSansTagbanwa_Regular_otf_start,
            HB_SCRIPT_TAI_LE => &_binary_resources_fonts_noto_NotoSansTaiLe_Regular_otf_start,
            HB_SCRIPT_TAI_THAM => &_binary_resources_fonts_noto_NotoSansTaiTham_Regular_otf_start,
            HB_SCRIPT_TAI_VIET => &_binary_resources_fonts_noto_NotoSansTaiViet_Regular_otf_start,
            HB_SCRIPT_TAKRI => &_binary_resources_fonts_noto_NotoSansTakri_Regular_otf_start,
            HB_SCRIPT_TAMIL => &_binary_resources_fonts_noto_NotoSerifTamil_Regular_otf_start,
            HB_SCRIPT_TANGSA => &_binary_resources_fonts_noto_NotoSansTangsa_Regular_otf_start,
            HB_SCRIPT_TELUGU => &_binary_resources_fonts_noto_NotoSerifTelugu_Regular_otf_start,
            HB_SCRIPT_THAANA => &_binary_resources_fonts_noto_NotoSansThaana_Regular_otf_start,
            HB_SCRIPT_THAI => &_binary_resources_fonts_noto_NotoSerifThai_Regular_otf_start,
            HB_SCRIPT_TIBETAN => &_binary_resources_fonts_noto_NotoSerifTibetan_Regular_otf_start,
            HB_SCRIPT_TIFINAGH => &_binary_resources_fonts_noto_NotoSansTifinagh_Regular_otf_start,
            HB_SCRIPT_TIRHUTA => &_binary_resources_fonts_noto_NotoSansTirhuta_Regular_otf_start,
            HB_SCRIPT_TOTO => &_binary_resources_fonts_noto_NotoSerifToto_Regular_otf_start,
            HB_SCRIPT_UGARITIC => &_binary_resources_fonts_noto_NotoSansUgaritic_Regular_otf_start,
            HB_SCRIPT_VAI => &_binary_resources_fonts_noto_NotoSansVai_Regular_otf_start,
            HB_SCRIPT_VITHKUQI => &_binary_resources_fonts_noto_NotoSerifVithkuqi_Regular_otf_start,
            HB_SCRIPT_WANCHO => &_binary_resources_fonts_noto_NotoSansWancho_Regular_otf_start,
            HB_SCRIPT_WARANG_CITI => {
                &_binary_resources_fonts_noto_NotoSansWarangCiti_Regular_otf_start
            }
            HB_SCRIPT_YEZIDI => &_binary_resources_fonts_noto_NotoSerifYezidi_Regular_otf_start,
            HB_SCRIPT_YI => &_binary_resources_fonts_noto_NotoSansYi_Regular_otf_start,
            HB_SCRIPT_ZANABAZAR_SQUARE => {
                &_binary_resources_fonts_noto_NotoSansZanabazarSquare_Regular_otf_start
            }

            HB_SYMBOL_MATHS => &_binary_resources_fonts_noto_NotoSansMath_Regular_otf_start,
            HB_SYMBOL_MUSIC => &_binary_resources_fonts_noto_NotoMusic_Regular_otf_start,
            HB_SYMBOL_MISC_ONE => &_binary_resources_fonts_noto_NotoSansSymbols_Regular_otf_start,
            HB_SCRIPT_BRAILLE | HB_SYMBOL_MISC_TWO => {
                &_binary_resources_fonts_noto_NotoSansSymbols2_Regular_otf_start
            }
            HB_SYMBOL_EMOJI => &_binary_resources_fonts_noto_NotoEmoji_Regular_ttf_start,

            _ => &_binary_resources_fonts_droid_DroidSansFallback_ttf_start,
        }
    }
}

#[inline]
fn script_from_code(code: u32) -> HbScript {
    // Can be updated when the font changes by comparing the expanded output of
    // `ttfdump -t cmap` for each font.
    match code {
        0x2032..=0x2037
        | 0x2057
        | 0x20D0..=0x20DC
        | 0x20E1
        | 0x20E5..=0x20EF
        | 0x2102
        | 0x210A..=0x210E
        | 0x2110..=0x2112
        | 0x2115
        | 0x2119..=0x211D
        | 0x2124
        | 0x2128
        | 0x212C
        | 0x212D
        | 0x212F..=0x2131
        | 0x2133..=0x2138
        | 0x213C..=0x2140
        | 0x2145..=0x2149
        | 0x2190..=0x21AE
        | 0x21B0..=0x21E5
        | 0x21F1
        | 0x21F2
        | 0x21F4..=0x22FF
        | 0x2308..=0x230B
        | 0x2310
        | 0x2319
        | 0x231C..=0x2321
        | 0x2336..=0x237A
        | 0x237C
        | 0x2395
        | 0x239B..=0x23B6
        | 0x23D0
        | 0x23DC..=0x23E1
        | 0x2474
        | 0x2475
        | 0x25AF
        | 0x25B3
        | 0x25B7
        | 0x25BD
        | 0x25C1
        | 0x25CA
        | 0x25CC
        | 0x25FB
        | 0x266D..=0x266F
        | 0x27C0..=0x27FF
        | 0x2900..=0x2AFF
        | 0x2B0E..=0x2B11
        | 0x2B30..=0x2B4C
        | 0x2BFE
        | 0xFF5B
        | 0xFF5D
        | 0x1D400..=0x1D454
        | 0x1D456..=0x1D49C
        | 0x1D49E
        | 0x1D49F
        | 0x1D4A2
        | 0x1D4A5
        | 0x1D4A6
        | 0x1D4A9..=0x1D4AC
        | 0x1D4AE..=0x1D4B9
        | 0x1D4BB
        | 0x1D4BD..=0x1D4C3
        | 0x1D4C5..=0x1D505
        | 0x1D507..=0x1D50A
        | 0x1D50D..=0x1D514
        | 0x1D516..=0x1D51C
        | 0x1D51E..=0x1D539
        | 0x1D53B..=0x1D53E
        | 0x1D540..=0x1D544
        | 0x1D546
        | 0x1D54A..=0x1D550
        | 0x1D552..=0x1D6A5
        | 0x1D6A8..=0x1D7CB
        | 0x1D7CE..=0x1D7FF
        | 0x1EE00..=0x1EE03
        | 0x1EE05..=0x1EE1F
        | 0x1EE21
        | 0x1EE22
        | 0x1EE24
        | 0x1EE27
        | 0x1EE29..=0x1EE32
        | 0x1EE34..=0x1EE37
        | 0x1EE39
        | 0x1EE3B
        | 0x1EE42
        | 0x1EE47
        | 0x1EE49
        | 0x1EE4B
        | 0x1EE4D..=0x1EE4F
        | 0x1EE51
        | 0x1EE52
        | 0x1EE54
        | 0x1EE57
        | 0x1EE59
        | 0x1EE5B
        | 0x1EE5D
        | 0x1EE5F
        | 0x1EE61
        | 0x1EE62
        | 0x1EE64
        | 0x1EE67..=0x1EE6A
        | 0x1EE6C..=0x1EE72
        | 0x1EE74..=0x1EE77
        | 0x1EE79..=0x1EE7C
        | 0x1EE7E
        | 0x1EE80..=0x1EE89
        | 0x1EE8B..=0x1EE9B
        | 0x1EEA1..=0x1EEA3
        | 0x1EEA5..=0x1EEA9
        | 0x1EEAB..=0x1EEBB
        | 0x1EEF0
        | 0x1EEF1 => HB_SYMBOL_MATHS,

        0x1D000..=0x1D0F5 | 0x1D100..=0x1D126 | 0x1D129..=0x1D1E8 | 0x1D200..=0x1D245 => {
            HB_SYMBOL_MUSIC
        }

        0x20DD..=0x20E0
        | 0x20E2..=0x20E4
        | 0x2160..=0x2183
        | 0x2185..=0x2188
        | 0x218A
        | 0x218B
        | 0x2300..=0x230F
        | 0x2311..=0x2315
        | 0x2317
        | 0x2322
        | 0x2323
        | 0x2329
        | 0x232A
        | 0x232C..=0x2335
        | 0x2380..=0x2394
        | 0x2396..=0x239A
        | 0x23BE..=0x23CD
        | 0x23D1..=0x23DB
        | 0x23E2..=0x23E8
        | 0x2460..=0x24FF
        | 0x260A..=0x260D
        | 0x2613
        | 0x2624..=0x262F
        | 0x2638..=0x263B
        | 0x263D..=0x2653
        | 0x2669..=0x267E
        | 0x2690..=0x269D
        | 0x26A2..=0x26A9
        | 0x26AD..=0x26BC
        | 0x26CE
        | 0x26E2..=0x26FF
        | 0x271D..=0x2721
        | 0x2776..=0x2793
        | 0x1F100..=0x1F10C
        | 0x1F110..=0x1F12F
        | 0x1F130..=0x1F16C
        | 0x1F170..=0x1F190
        | 0x1F19B..=0x1F1AC
        | 0x1F546..=0x1F549
        | 0x1F54F
        | 0x1F610
        | 0x1F700..=0x1F773 => HB_SYMBOL_MISC_ONE,

        0x2022
        | 0x21AF
        | 0x21E6..=0x21F0
        | 0x21F3
        | 0x2316
        | 0x2318
        | 0x231A
        | 0x231B
        | 0x2324..=0x2328
        | 0x232B
        | 0x237B
        | 0x237D..=0x237F
        | 0x23CE
        | 0x23CF
        | 0x23E9
        | 0x23ED..=0x23EF
        | 0x23F1..=0x23FF
        | 0x2400..=0x2426
        | 0x2440..=0x244A
        | 0x25A0..=0x2609
        | 0x260E..=0x2612
        | 0x2614..=0x2623
        | 0x2630..=0x2637
        | 0x263C
        | 0x2654..=0x2668
        | 0x267F..=0x268F
        | 0x269E..=0x26A1
        | 0x26AA..=0x26AC
        | 0x26BD..=0x26CD
        | 0x26CF..=0x26E1
        | 0x2700..=0x2704
        | 0x2706..=0x2709
        | 0x270B..=0x271C
        | 0x2722..=0x2727
        | 0x2729..=0x274B
        | 0x274D
        | 0x274F..=0x2752
        | 0x2756..=0x2775
        | 0x2794
        | 0x2798..=0x27AF
        | 0x27B1..=0x27BE
        | 0x2800..=0x28FF
        | 0x2B00..=0x2B0D
        | 0x2B12..=0x2B2F
        | 0x2B4D..=0x2B73
        | 0x2B76..=0x2B95
        | 0x2B97..=0x2BFD
        | 0x2BFF
        | 0x4DC0..=0x4DFF
        | 0xFFF9..=0xFFFB
        | 0x10140..=0x1018E
        | 0x10190..=0x1019C
        | 0x101A0
        | 0x101D0..=0x101FD
        | 0x102E0..=0x102FB
        | 0x10E60..=0x10E7E
        | 0x1D2E0..=0x1D2F3
        | 0x1D300..=0x1D356
        | 0x1D360..=0x1D378
        | 0x1F000..=0x1F02B
        | 0x1F030..=0x1F093
        | 0x1F0A0..=0x1F0AE
        | 0x1F0B1..=0x1F0BF
        | 0x1F0C1..=0x1F0CF
        | 0x1F0D1..=0x1F0F5
        | 0x1F30D..=0x1F30F
        | 0x1F315
        | 0x1F31C
        | 0x1F321..=0x1F32C
        | 0x1F336
        | 0x1F378
        | 0x1F37D
        | 0x1F394..=0x1F39F
        | 0x1F3A7
        | 0x1F3AC..=0x1F3AE
        | 0x1F3C2
        | 0x1F3CB..=0x1F3CE
        | 0x1F3D4..=0x1F3DF
        | 0x1F3ED
        | 0x1F3F1..=0x1F3F3
        | 0x1F3F5..=0x1F3F7
        | 0x1F408
        | 0x1F415
        | 0x1F41F
        | 0x1F426
        | 0x1F43F
        | 0x1F441
        | 0x1F446..=0x1F449
        | 0x1F44C..=0x1F44E
        | 0x1F453
        | 0x1F46A
        | 0x1F47D
        | 0x1F4A3
        | 0x1F4B0
        | 0x1F4B3
        | 0x1F4B9
        | 0x1F4BB
        | 0x1F4BF
        | 0x1F4C8..=0x1F4CB
        | 0x1F4DA
        | 0x1F4DF
        | 0x1F4E4..=0x1F4E6
        | 0x1F4EA..=0x1F4ED
        | 0x1F4F9..=0x1F4FB
        | 0x1F4FD
        | 0x1F4FE
        | 0x1F503
        | 0x1F507..=0x1F50A
        | 0x1F50D
        | 0x1F512
        | 0x1F513
        | 0x1F53E..=0x1F545
        | 0x1F54A
        | 0x1F550..=0x1F579
        | 0x1F57B..=0x1F594
        | 0x1F597..=0x1F5A3
        | 0x1F5A5..=0x1F5FA
        | 0x1F650..=0x1F67F
        | 0x1F687
        | 0x1F68D
        | 0x1F691
        | 0x1F694
        | 0x1F698
        | 0x1F6AD
        | 0x1F6B2
        | 0x1F6B9
        | 0x1F6BA
        | 0x1F6BC
        | 0x1F6C6..=0x1F6CB
        | 0x1F6CD..=0x1F6CF
        | 0x1F6D3..=0x1F6D7
        | 0x1F6E0..=0x1F6EA
        | 0x1F6F0..=0x1F6F3
        | 0x1F6F7..=0x1F6FC
        | 0x1F780..=0x1F7D8
        | 0x1F7E0..=0x1F7EB
        | 0x1F800..=0x1F80B
        | 0x1F810..=0x1F847
        | 0x1F850..=0x1F859
        | 0x1F860..=0x1F887
        | 0x1F890..=0x1F8AD
        | 0x1F8B0..=0x1F8B1
        | 0x1F93B
        | 0x1F946
        | 0x1FA00..=0x1FA53
        | 0x1FA60..=0x1FA6D
        | 0x1FA70..=0x1FA74
        | 0x1FA78..=0x1FA7A
        | 0x1FA80..=0x1FA86
        | 0x1FA90..=0x1FAA8
        | 0x1FAB0..=0x1FAB6
        | 0x1FAC0..=0x1FAC2
        | 0x1FAD0..=0x1FAD6
        | 0x1FB00..=0x1FBCA
        | 0x1FBF0..=0x1FBF9 => HB_SYMBOL_MISC_TWO,

        0x2049
        | 0x2122
        | 0x2139
        | 0x23EA..=0x23EC
        | 0x23F0
        | 0x2705
        | 0x2708..=0x270C
        | 0x2728
        | 0x274C
        | 0x274E
        | 0x2753..=0x2755
        | 0x2795..=0x2797
        | 0x27B0
        | 0x27BF
        | 0x3030
        | 0x303D
        | 0x3297
        | 0x3299
        | 0xFEFF
        | 0x1F191..=0x1F19A
        | 0x1F1E6..=0x1F1FF
        | 0x1F201
        | 0x1F202
        | 0x1F21A
        | 0x1F22F
        | 0x1F232..=0x1F23A
        | 0x1F250
        | 0x1F251
        | 0x1F300..=0x1F320
        | 0x1F330..=0x1F335
        | 0x1F337..=0x1F37C
        | 0x1F380..=0x1F393
        | 0x1F3A0..=0x1F3C4
        | 0x1F3C6..=0x1F3CA
        | 0x1F3E0..=0x1F3F0
        | 0x1F400..=0x1F429
        | 0x1F42B..=0x1F43E
        | 0x1F440
        | 0x1F442..=0x1F4F7
        | 0x1F4F9..=0x1F4FC
        | 0x1F500..=0x1F53D
        | 0x1F5FB..=0x1F640
        | 0x1F645..=0x1F64F
        | 0x1F680..=0x1F697
        | 0x1F699..=0x1F6C5
        | 0xFE4E5..=0xFE4EE
        | 0xFE82C
        | 0xFE82E..=0xFE837 => HB_SYMBOL_EMOJI,

        _ => HB_SCRIPT_UNKNOWN,
    }
}

/// A font weight compatible with CSS [font-weight](https://www.w3.org/TR/2026/WD-css-fonts-4-20261203/#font-weight-prop)
/// and the OpenType [weight axis](https://learn.microsoft.com/en-us/typography/opentype/spec/dvaraxistag_wght).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct FontWeight(f32);

/// An error returned when a font weight is outside the valid range.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
#[error("font weight must be in the range 1 to 1000 (got {0})")]
pub struct FontWeightOutOfRange(pub f32);

impl FontWeight {
    pub const MIN: f32 = 1.0;
    pub const MAX: f32 = 1000.0;
    pub const NORMAL: Self = Self(400.0);
    pub const BOLD: Self = Self(700.0);
    pub fn new(value: f32) -> Result<Self, FontWeightOutOfRange> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(FontWeightOutOfRange(value))
        }
    }
    pub const fn get(self) -> f32 {
        self.0
    }
    /// Creates a font weight from a font style name.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cadmus_core::font::FontWeight;
    /// assert_eq!(FontWeight::from_style_name("Extra Bold").unwrap().get(), 800.0);
    /// assert_eq!(FontWeight::from_style_name("Semi-Bold").unwrap().get(), 600.0);
    /// assert_eq!(FontWeight::from_style_name("Semicondensed"), None);
    /// ```
    pub fn from_style_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase().replace([' ', '-'], "");
        let value = if name.contains("thin") {
            100.0
        } else if name.contains("extralight") || name.contains("ultralight") {
            200.0
        } else if name.contains("light") {
            300.0
        } else if name.contains("medium") {
            500.0
        } else if name.contains("semibold") || name.contains("demibold") {
            600.0
        } else if name.contains("extrabold") || name.contains("ultrabold") {
            800.0
        } else if name.contains("black") || name.contains("heavy") {
            900.0
        } else {
            return None;
        };
        Some(Self(value))
    }
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl TryFrom<f32> for FontWeight {
    type Error = FontWeightOutOfRange;
    fn try_from(value: f32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl TryFrom<u16> for FontWeight {
    type Error = FontWeightOutOfRange;
    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Self::new(value as f32)
    }
}

impl From<FontWeight> for f32 {
    fn from(weight: FontWeight) -> Self {
        weight.0
    }
}

/// A font width compatible with CSS [font-width](https://www.w3.org/TR/2026/WD-css-fonts-4-20261203/#font-width-prop)
/// and the OpenType [width axis](https://learn.microsoft.com/en-us/typography/opentype/spec/dvaraxistag_wdth).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct FontWidth(f32);

/// An error returned when a font width is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
#[error("font width must be finite and strictly greater than zero (got {0})")]
pub struct InvalidFontWidth(pub f32);

impl FontWidth {
    pub const NORMAL: Self = Self(100.0);
    pub fn new(value: f32) -> Result<Self, InvalidFontWidth> {
        if value.is_finite() && value > 0.0 {
            Ok(Self(value))
        } else {
            Err(InvalidFontWidth(value))
        }
    }
    pub const fn get(self) -> f32 {
        self.0
    }
    /// Creates a font width from OS/2 [usWidthClass](https://learn.microsoft.com/en-us/typography/opentype/spec/os2#uswidthclass).
    ///
    /// OpenType defines nine width classes:
    ///
    /// | Class | Width |
    /// |------:|------:|
    /// | 1 | 50.0 |
    /// | 2 | 62.5 |
    /// | 3 | 75.0 |
    /// | 4 | 87.5 |
    /// | 5 | 100.0 |
    /// | 6 | 112.5 |
    /// | 7 | 125.0 |
    /// | 8 | 150.0 |
    /// | 9 | 200.0 |
    ///
    /// Returns `None` for invalid values.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cadmus_core::font::FontWidth;
    /// assert_eq!(FontWidth::from_us_width_class(5).unwrap().get(), 100.0);
    /// assert_eq!(FontWidth::from_us_width_class(1).unwrap().get(), 50.0);
    /// assert_eq!(FontWidth::from_us_width_class(10), None);
    /// ```
    pub fn from_us_width_class(class: u16) -> Option<Self> {
        let value = match class {
            1 => 50.0,
            2 => 62.5,
            3 => 75.0,
            4 => 87.5,
            5 => 100.0,
            6 => 112.5,
            7 => 125.0,
            8 => 150.0,
            9 => 200.0,
            _ => return None,
        };
        Some(Self(value))
    }
    /// Creates a font width from a font style name.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cadmus_core::font::FontWidth;
    /// assert_eq!(FontWidth::from_style_name("Ultra Condensed").unwrap().get(), 50.0);
    /// assert_eq!(FontWidth::from_style_name("Semi-Expanded").unwrap().get(), 112.5);
    /// assert_eq!(FontWidth::from_style_name("Semibold"), None);
    /// ```
    pub fn from_style_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase().replace([' ', '-'], "");
        let value = if name.contains("ultracondensed") {
            50.0
        } else if name.contains("extracondensed") {
            62.5
        } else if name.contains("semicondensed") {
            87.5
        } else if name.contains("condensed") {
            75.0
        } else if name.contains("semiexpanded") {
            112.5
        } else if name.contains("extraexpanded") {
            150.0
        } else if name.contains("ultraexpanded") {
            200.0
        } else if name.contains("expanded") {
            125.0
        } else {
            return None;
        };
        Some(Self(value))
    }
}

impl Default for FontWidth {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl TryFrom<f32> for FontWidth {
    type Error = InvalidFontWidth;
    fn try_from(value: f32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<FontWidth> for f32 {
    fn from(width: FontWidth) -> Self {
        width.0
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct FontSpec {
    pub size: u32,
    pub style: FontStyle,
    pub weight: FontWeight,
    pub width: FontWidth,
}

impl Default for FontSpec {
    fn default() -> Self {
        Self {
            style: FontStyle::default(),
            size: FONT_SIZES[1],
            weight: FontWeight::default(),
            width: FontWidth::default(),
        }
    }
}

pub struct FontLibrary(*mut FtLibrary);

pub struct FontOpener(Rc<FontLibrary>);

pub struct Font {
    lib: Rc<FontLibrary>,
    face: *mut FtFace,
    font: *mut HbFont,
    spec: Option<FontSpec>,
    dpi: u16,
    // used as truncation mark
    pub ellipsis: RenderPlan,
    // lowercase and uppercase x heights
    pub x_heights: (u32, u32),
    space_codepoint: u32,
}

impl FontOpener {
    pub fn new() -> Result<FontOpener, Error> {
        unsafe {
            let mut lib = ptr::null_mut();
            let ret = FT_Init_FreeType(&mut lib);
            if ret != FT_ERR_OK {
                Err(Error::from(FreetypeError::from(ret)))
            } else {
                Ok(FontOpener(Rc::new(FontLibrary(lib))))
            }
        }
    }

    pub fn open_face<P: AsRef<Path>>(&self, path: P, face_index: u16) -> Result<Font, Error> {
        unsafe {
            let mut face = ptr::null_mut();
            let c_path = CString::new(path.as_ref().as_os_str().as_bytes()).unwrap();
            let ret = FT_New_Face(
                (self.0).0,
                c_path.as_ptr(),
                face_index as libc::c_long,
                &mut face,
            );
            if ret != FT_ERR_OK {
                return Err(Error::from(FreetypeError::from(ret)));
            }
            let font = ptr::null_mut();
            let ellipsis = RenderPlan::default();
            let x_heights = (0, 0);
            let space_codepoint = FT_Get_Char_Index(face, ' ' as libc::c_ulong);
            Ok(Font {
                lib: self.0.clone(),
                face,
                font,
                spec: None,
                dpi: 0,
                ellipsis,
                x_heights,
                space_codepoint,
            })
        }
    }

    pub fn open<P: AsRef<Path>>(&self, path: P) -> Result<Font, Error> {
        self.open_face(path, 0)
    }

    pub fn open_memory(&self, buf: &[u8]) -> Result<Font, Error> {
        unsafe {
            let mut face = ptr::null_mut();
            let ret = FT_New_Memory_Face(
                (self.0).0,
                buf.as_ptr() as *const FtByte,
                buf.len() as libc::c_long,
                0,
                &mut face,
            );
            if ret != FT_ERR_OK {
                return Err(Error::from(FreetypeError::from(ret)));
            }
            let ellipsis = RenderPlan::default();
            let font = ptr::null_mut();
            let x_heights = (0, 0);
            let space_codepoint = FT_Get_Char_Index(face, ' ' as libc::c_ulong);
            Ok(Font {
                lib: self.0.clone(),
                face,
                font,
                spec: None,
                dpi: 0,
                ellipsis,
                x_heights,
                space_codepoint,
            })
        }
    }
}

impl Font {
    /// Returns the font face’s family name as an ASCII string.
    ///
    /// The returned string is borrowed from the FT_Face and is valid while
    /// this `Font` is alive.
    pub fn family_name(&self) -> Option<&str> {
        unsafe {
            let ptr = (*self.face).family_name;
            if ptr.is_null() {
                return None;
            }
            CStr::from_ptr(ptr).to_str().ok()
        }
    }

    /// Returns the font face’s style name as an ASCII string.
    ///
    /// The returned string is borrowed from the FT_Face and is valid while
    /// this `Font` is alive.
    pub fn style_name(&self) -> Option<&str> {
        unsafe {
            let ptr = (*self.face).style_name;
            if ptr.is_null() {
                return None;
            }
            CStr::from_ptr(ptr).to_str().ok()
        }
    }

    /// Returns the number of faces in the font file. This `Font` represents
    /// only one of the faces in the font file.
    pub fn num_faces(&self) -> u16 {
        unsafe { (*self.face).num_faces.clamp(0, u16::MAX as libc::c_long) as u16 }
    }

    /// Returns a reference to the font face’s [OS/2 table](https://learn.microsoft.com/en-us/typography/opentype/spec/os2).
    ///
    /// Returns `None` if there is no OS/2 table or if there is an error when
    /// FreeType gets the table,
    ///
    /// The returned table data is owned by the underlying FT_Face and
    /// disappears with this `Font`.
    fn os2(&self) -> Option<&FtSfntOs2> {
        unsafe {
            let os2 = FT_Get_Sfnt_Table(self.face, FT_SFNT_OS2) as *const FtSfntOs2;
            if os2.is_null() {
                return None;
            }
            let os2 = &*os2;
            if os2.version == 0xFFFF {
                return None;
            }
            Some(os2)
        }
    }

    /// Returns whether FreeType identifies this font face as bold.
    pub fn is_bold(&self) -> bool {
        unsafe { (*self.face).style_flags & FT_STYLE_FLAG_BOLD != 0 }
    }

    /// Returns whether FreeType identifies this font face as italic.
    pub fn is_italic(&self) -> bool {
        unsafe { (*self.face).style_flags & FT_STYLE_FLAG_ITALIC != 0 }
    }

    pub fn weight(&self) -> FontWeight {
        self.os2()
            .and_then(|os2| FontWeight::new(os2.us_weight_class as f32).ok())
            .or_else(|| self.style_name().and_then(FontWeight::from_style_name))
            .unwrap_or_else(|| {
                if self.is_bold() {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                }
            })
    }

    pub fn width(&self) -> FontWidth {
        self.os2()
            .and_then(|os2| FontWidth::from_us_width_class(os2.us_width_class))
            .or_else(|| self.style_name().and_then(FontWidth::from_style_name))
            .unwrap_or(FontWidth::NORMAL)
    }

    /// Returns the supported ranges of the face’s registered variation axes.
    ///
    /// Unregistered axes are not included.
    ///
    /// Returns `None` if there is an error when FreeType retrieves the
    /// variation data.
    ///
    /// The returned VariationAxes value is independent of FreeType-owned
    /// memory, which is released before returning.
    fn variation_axes(&self) -> Option<VariationAxes> {
        unsafe {
            let mut mm_var = ptr::null_mut();
            if FT_Get_MM_Var(self.face, &mut mm_var) != FT_ERR_OK {
                return None;
            }
            if mm_var.is_null() {
                return None;
            }
            let mm = &*mm_var;
            let mut result = VariationAxes {
                ital: None,
                opsz: None,
                slnt: None,
                wdth: None,
                wght: None,
            };
            for i in 0..mm.num_axis as usize {
                let axis = &*mm.axis.add(i);
                let info = Axis {
                    min: axis.minimum as f32 / 65536.0,
                    max: axis.maximum as f32 / 65536.0,
                };
                match axis.tag as u32 {
                    TAG_ITAL => result.ital = Some(info),
                    TAG_OPSZ => result.opsz = Some(info),
                    TAG_SLNT => result.slnt = Some(info),
                    TAG_WDTH => result.wdth = Some(info),
                    TAG_WGHT => result.wght = Some(info),
                    _ => {}
                }
            }
            FT_Done_MM_Var(self.lib.0, mm_var);
            Some(result)
        }
    }

    /// Configures the font face for the requested spec and resolution.
    ///
    /// The provided spec and resolution are passed to FreeType and HarfBuzz.
    /// This updates the FT_Size, HarfBuzz ptem, variable design
    /// coordinates for both FreeType and HarfBuzz, and the cached plans and
    /// metrics.
    ///
    /// Calling this method repeatedly with identical values is not expensive.
    ///
    /// Errors are handled internally.
    pub fn configure(&mut self, spec: FontSpec, dpi: u16) {
        if self.spec == Some(spec) && self.dpi == dpi {
            return;
        }
        let ptem = spec.size as f32 / 64.0;
        unsafe {
            let ret =
                FT_Set_Char_Size(self.face, spec.size as FtF26Dot6, 0, dpi as libc::c_uint, 0);
            if ret != FT_ERR_OK {
                return;
            }
            if self.font.is_null() {
                self.font = hb_ft_font_create_referenced(self.face);
            } else {
                hb_ft_font_changed(self.font);
            }
            hb_font_set_ptem(self.font, ptem);
        }
        let variations_result = self.set_variations(&[
            (
                TAG_ITAL,
                if spec.style == FontStyle::Normal {
                    0.0
                } else {
                    1.0
                },
            ),
            (TAG_OPSZ, ptem),
            (
                TAG_SLNT,
                if spec.style == FontStyle::Normal {
                    0.0
                } else {
                    -12.0
                },
            ),
            (TAG_WDTH, spec.width.into()),
            (TAG_WGHT, spec.weight.into()),
        ]);
        self.ellipsis = self.plan("…", None, None);
        self.x_heights = (self.height('x'), self.height('X'));
        if variations_result {
            self.dpi = dpi;
            self.spec = Some(spec);
        }
    }

    /// Applies the requested coordinates to the font face’s variation axes.
    ///
    /// Each spec entry consists of an OpenType axis tag and the design
    /// coordinate for that axis, which will be clamped if not in the range
    /// supported by the font face.
    ///
    /// Axes not specified retain their default coordinates; values set
    /// previously are not preserved. Axes not present in the font are ignored.
    /// Unrecognized tags are ignored and axes not specified retain
    /// their default coordinates. Values set previously are not preserved.
    ///
    /// Returns `false` if FreeType fails to retrieve or apply variation data.
    fn set_variations(&mut self, specs: &[(u32, f32)]) -> bool {
        unsafe {
            let mut varia = ptr::null_mut();
            let ret = FT_Get_MM_Var(self.face, &mut varia);

            if ret != FT_ERR_OK {
                return false;
            }

            let axes_count = (*varia).num_axis as usize;
            let mut coords: Vec<FtFixed> = (0..axes_count)
                .map(|i| (*(*varia).axis.add(i)).def)
                .collect();

            for &(tag, value) in specs {
                for (i, coord) in coords.iter_mut().enumerate() {
                    let axis = &*(*varia).axis.add(i);

                    if axis.tag == tag as libc::c_ulong {
                        *coord = ((value * 65536.0) as FtFixed).clamp(axis.minimum, axis.maximum);
                        break;
                    }
                }
            }

            let ret = FT_Set_Var_Design_Coordinates(
                self.face,
                coords.len() as libc::c_uint,
                coords.as_ptr(),
            );

            if ret == FT_ERR_OK && !self.font.is_null() {
                hb_ft_font_changed(self.font);
            }

            FT_Done_MM_Var(self.lib.0, varia);

            ret == FT_ERR_OK
        }
    }

    #[inline]
    unsafe fn patch(
        &mut self,
        txt: &str,
        features: &[HbFeature],
        render_plan: &mut RenderPlan,
        missing_glyphs: Vec<(usize, usize)>,
        buf: *mut HbBuffer,
    ) {
        unsafe {
            let mut drift = 0;
            for (mut start, mut end) in missing_glyphs.into_iter() {
                start = (start as i32 + drift).max(0) as usize;
                end = (end as i32 + drift).max(0) as usize;
                hb_buffer_clear_contents(buf);
                let start_index = render_plan.glyphs[start].cluster;
                let end_index = render_plan
                    .glyphs
                    .get(end)
                    .map(|g| g.cluster)
                    .unwrap_or_else(|| txt.len());
                let chunk = &txt[start_index..end_index];
                hb_buffer_add_utf8(
                    buf,
                    chunk.as_ptr() as *const libc::c_char,
                    chunk.len() as libc::c_int,
                    0,
                    -1,
                );
                hb_buffer_guess_segment_properties(buf);
                let mut script = hb_buffer_get_script(buf);
                if (script == HB_SCRIPT_INVALID || script == HB_SCRIPT_UNKNOWN)
                    && let Some(c) = chunk.chars().next()
                {
                    script = script_from_code(u32::from(c));
                }
                let font_data = font_data_from_script(script);
                let mut face = ptr::null_mut();
                let face_error = FT_New_Memory_Face(
                    (self.lib).0,
                    font_data.as_ptr() as *const FtByte,
                    font_data.len() as libc::c_long,
                    0,
                    &mut face,
                );
                if face_error != 0 || face.is_null() {
                    hb_buffer_destroy(buf);
                    tracing::warn!(face_error = face_error, "there has been a face_error");

                    continue;
                }
                FT_Set_Pixel_Sizes(face, (*(*self.face).size).metrics.x_ppem as libc::c_uint, 0);
                let font = hb_ft_font_create_referenced(face);
                hb_shape(font, buf, features.as_ptr(), features.len() as libc::c_uint);
                let len = hb_buffer_get_length(buf) as usize;
                let info = hb_buffer_get_glyph_infos(buf, ptr::null_mut());
                let pos = hb_buffer_get_glyph_positions(buf, ptr::null_mut());
                let mut glyphs = Vec::with_capacity(len);

                for i in 0..len {
                    let pos_i = &*pos.add(i);
                    let info_i = &*info.add(i);
                    render_plan.width += pos_i.x_advance >> 6;
                    glyphs.push(GlyphPlan {
                        codepoint: info_i.codepoint,
                        cluster: start_index + info_i.cluster as usize,
                        advance: pt!(pos_i.x_advance >> 6, pos_i.y_advance >> 6),
                        offset: pt!(pos_i.x_offset >> 6, -pos_i.y_offset >> 6),
                    });
                    render_plan.scripts.insert(start + i, script);
                }

                render_plan.glyphs.splice(start..end, glyphs);
                drift += len as i32 - (end - start) as i32;

                hb_font_destroy(font);
                FT_Done_Face(face);
            }
        }
    }

    pub fn plan<S: AsRef<str>>(
        &mut self,
        text: S,
        max_width: Option<i32>,
        features: Option<&[String]>,
    ) -> RenderPlan {
        unsafe {
            let buf = hb_buffer_create();
            hb_buffer_add_utf8(
                buf,
                text.as_ref().as_ptr() as *const libc::c_char,
                text.as_ref().len() as libc::c_int,
                0,
                -1,
            );

            // If the direction is RTL, the clusters are given in reverse order.
            hb_buffer_set_direction(buf, HB_DIRECTION_LTR);
            hb_buffer_guess_segment_properties(buf);

            let features_vec: Vec<HbFeature> = features
                .map(|ftr| {
                    ftr.iter()
                        .filter_map(|f| {
                            let mut feature = HbFeature::default();
                            let ret = hb_feature_from_string(
                                f.as_ptr() as *const libc::c_char,
                                f.len() as libc::c_int,
                                &mut feature,
                            );
                            if ret == 1 { Some(feature) } else { None }
                        })
                        .collect()
                })
                .unwrap_or_default();

            hb_shape(
                self.font,
                buf,
                features_vec.as_ptr(),
                features_vec.len() as libc::c_uint,
            );

            let len = hb_buffer_get_length(buf) as usize;
            let info = hb_buffer_get_glyph_infos(buf, ptr::null_mut());
            let pos = hb_buffer_get_glyph_positions(buf, ptr::null_mut());
            let mut render_plan = RenderPlan::default();
            let mut missing_glyphs = Vec::new();

            for i in 0..len {
                let pos_i = &*pos.add(i);
                let info_i = &*info.add(i);
                if info_i.codepoint == 0 {
                    if let Some((start, end)) = missing_glyphs.pop() {
                        if i == end {
                            missing_glyphs.push((start, end + 1));
                        } else {
                            missing_glyphs.push((start, end));
                            missing_glyphs.push((i, i + 1));
                        }
                    } else {
                        missing_glyphs.push((i, i + 1));
                    }
                } else {
                    render_plan.width += pos_i.x_advance >> 6;
                }
                let glyph = GlyphPlan {
                    codepoint: info_i.codepoint,
                    cluster: info_i.cluster as usize,
                    advance: pt!(pos_i.x_advance >> 6, pos_i.y_advance >> 6),
                    offset: pt!(pos_i.x_offset >> 6, -pos_i.y_offset >> 6),
                };
                render_plan.glyphs.push(glyph);
            }

            self.patch(
                text.as_ref(),
                &features_vec,
                &mut render_plan,
                missing_glyphs,
                buf,
            );

            hb_buffer_destroy(buf);

            if let Some(mw) = max_width {
                self.crop_right(&mut render_plan, mw);
            }

            render_plan
        }
    }

    #[inline]
    pub fn crop_right(&self, render_plan: &mut RenderPlan, max_width: i32) {
        if render_plan.width <= max_width {
            return;
        }

        render_plan.width += self.ellipsis.width;

        while let Some(gp) = render_plan.glyphs.pop() {
            render_plan.width -= gp.advance.x;
            if render_plan.width <= max_width {
                break;
            }
        }

        let len = render_plan.glyphs.len();
        render_plan.scripts.retain(|&k, _| k < len);
        render_plan
            .glyphs
            .extend_from_slice(&self.ellipsis.glyphs[..]);
    }

    #[inline]
    pub fn trim_left(&self, render_plan: &mut RenderPlan) {
        if render_plan.glyphs.is_empty() {
            return;
        }

        let mut i = 0;

        while render_plan.glyphs[i].codepoint == self.space_codepoint {
            render_plan.width -= render_plan.glyphs[i].advance.x;
            i += 1;
        }

        render_plan.glyphs.drain(..i);
        render_plan.scripts = render_plan
            .scripts
            .iter()
            .filter_map(|(&k, &v)| if k < i { None } else { Some((k - i, v)) })
            .collect();
    }

    #[inline]
    pub fn crop_around(&self, render_plan: &mut RenderPlan, index: usize, max_width: i32) -> usize {
        if render_plan.width <= max_width {
            return 0;
        }

        let len = render_plan.glyphs.len();
        let mut width = 0;
        let mut polarity = 0;
        let mut upper_index = index;
        let mut lower_index = index as i32 - 1;

        loop {
            let next_width;
            if upper_index < len && (polarity % 2 == 0 || lower_index < 0) {
                next_width = width + render_plan.glyphs[upper_index].advance.x;
                if next_width > max_width {
                    break;
                } else {
                    width = next_width;
                }
                upper_index += 1;
            } else if lower_index >= 0 && (polarity % 2 == 1 || upper_index == len) {
                next_width = width + render_plan.glyphs[lower_index as usize].advance.x;
                if next_width > max_width {
                    break;
                } else {
                    width = next_width;
                }
                lower_index -= 1;
            }
            polarity += 1;
        }

        if upper_index < len {
            width += self.ellipsis.width;
            upper_index -= 1;
            while width > max_width && upper_index > (lower_index.max(0) as usize) {
                width -= render_plan.glyphs[upper_index].advance.x;
                upper_index -= 1;
            }
            render_plan.glyphs.truncate(upper_index + 1);
            render_plan
                .glyphs
                .extend_from_slice(&self.ellipsis.glyphs[..]);
        }

        if lower_index >= 0 {
            width += self.ellipsis.width;
            lower_index += 1;
            while width > max_width && (lower_index as usize) < upper_index {
                width -= render_plan.glyphs[lower_index as usize].advance.x;
                lower_index += 1;
            }
            render_plan.glyphs = self
                .ellipsis
                .glyphs
                .iter()
                .chain(render_plan.glyphs[lower_index as usize..].iter())
                .cloned()
                .collect();
        }

        render_plan
            .scripts
            .retain(|&k, _| k >= lower_index.max(0) as usize && k <= upper_index);
        if lower_index > 0 {
            render_plan.scripts = render_plan
                .scripts
                .drain()
                .map(|(k, v)| (k - lower_index as usize + 1, v))
                .collect();
        }
        render_plan.width = width;

        if lower_index < 0 {
            0
        } else {
            lower_index as usize
        }
    }

    pub fn cut_point(&self, render_plan: &RenderPlan, max_width: i32) -> (usize, i32) {
        let mut width = render_plan.width;
        let glyphs = &render_plan.glyphs;
        let mut i = glyphs.len() - 1;

        width -= glyphs[i].advance.x;

        while i > 0 && width > max_width {
            i -= 1;
            width -= glyphs[i].advance.x;
        }

        let j = i;
        let last_width = width;

        while i > 0 && glyphs[i].codepoint != self.space_codepoint {
            i -= 1;
            width -= glyphs[i].advance.x;
        }

        if i == 0 {
            i = j;
            width = last_width;
        }

        (i, width)
    }

    pub fn render(
        &mut self,
        fb: &mut dyn Framebuffer,
        color: Color,
        render_plan: &RenderPlan,
        origin: Point,
    ) {
        unsafe {
            let mut pos = origin;
            let mut fallback_faces = FxHashMap::default();

            for (index, glyph) in render_plan.glyphs.iter().enumerate() {
                let face = if let Some(script) = render_plan.scripts.get(&index) {
                    *fallback_faces.entry(script).or_insert_with(|| {
                        let font_data = font_data_from_script(*script);
                        let mut face = ptr::null_mut();
                        FT_New_Memory_Face(
                            (self.lib).0,
                            font_data.as_ptr() as *const FtByte,
                            font_data.len() as libc::c_long,
                            0,
                            &mut face,
                        );
                        FT_Set_Pixel_Sizes(
                            face,
                            (*(*self.face).size).metrics.x_ppem as libc::c_uint,
                            0,
                        );
                        face
                    })
                } else {
                    self.face
                };

                FT_Load_Glyph(face, glyph.codepoint, FT_LOAD_RENDER | FT_LOAD_NO_HINTING);

                let glyph_slot = (*face).glyph;
                let top_left =
                    pos + glyph.offset + pt!((*glyph_slot).bitmap_left, -(*glyph_slot).bitmap_top);
                let bitmap = &(*glyph_slot).bitmap;

                for y in 0..bitmap.rows {
                    for x in 0..bitmap.width {
                        let blackness = *bitmap.buffer.offset((bitmap.pitch * y + x) as isize);
                        let alpha = blackness as f32 / 255.0;
                        let pt = top_left + pt!(x, y);
                        fb.set_blended_pixel(pt.x as u32, pt.y as u32, color, alpha);
                    }
                }

                pos += glyph.advance;
            }

            for (_, face) in fallback_faces {
                FT_Done_Face(face);
            }
        }
    }

    /// Renders a render plan as a sparse ink pattern: a glyph pixel is
    /// black only when its blue-noise threshold falls below the pixel's
    /// coverage scaled by `coverage`, so values below 255 thin the strokes
    /// into a dotted texture. Unlike `render`, no antialiased blending
    /// happens — the result is pure on/off pixels, safe for monochrome
    /// e-ink waveform modes.
    ///
    /// Used by views that encode color information as ink density on a
    /// monochrome display.
    pub fn render_textured(
        &mut self,
        fb: &mut dyn Framebuffer,
        coverage: u8,
        render_plan: &RenderPlan,
        origin: Point,
    ) {
        unsafe {
            let mut pos = origin;
            let mut fallback_faces = FxHashMap::default();

            for (index, glyph) in render_plan.glyphs.iter().enumerate() {
                let face = if let Some(script) = render_plan.scripts.get(&index) {
                    *fallback_faces.entry(script).or_insert_with(|| {
                        let font_data = font_data_from_script(*script);
                        let mut face = ptr::null_mut();
                        FT_New_Memory_Face(
                            (self.lib).0,
                            font_data.as_ptr() as *const FtByte,
                            font_data.len() as libc::c_long,
                            0,
                            &mut face,
                        );
                        FT_Set_Pixel_Sizes(
                            face,
                            (*(*self.face).size).metrics.x_ppem as libc::c_uint,
                            0,
                        );
                        face
                    })
                } else {
                    self.face
                };

                FT_Load_Glyph(face, glyph.codepoint, FT_LOAD_RENDER | FT_LOAD_NO_HINTING);

                let glyph_slot = (*face).glyph;
                let top_left =
                    pos + glyph.offset + pt!((*glyph_slot).bitmap_left, -(*glyph_slot).bitmap_top);
                let bitmap = &(*glyph_slot).bitmap;

                for y in 0..bitmap.rows {
                    for x in 0..bitmap.width {
                        let blackness = *bitmap.buffer.offset((bitmap.pitch * y + x) as isize);
                        if blackness == 0 {
                            continue;
                        }
                        // Widen before scaling: u8 saturating multiplication
                        // would clamp every dense pixel to 255, collapsing
                        // all coverage levels into solid black.
                        let ink = (u16::from(blackness) * u16::from(coverage) / 255) as u8;
                        let pt = top_left + pt!(x, y);
                        if noise_bit(pt.x as u32, pt.y as u32, ink) {
                            fb.set_pixel(pt.x as u32, pt.y as u32, BLACK);
                        }
                    }
                }

                pos += glyph.advance;
            }

            for (_, face) in fallback_faces {
                FT_Done_Face(face);
            }
        }
    }

    pub fn height(&self, c: char) -> u32 {
        unsafe {
            FT_Load_Char(self.face, c as libc::c_ulong, FT_LOAD_DEFAULT);
            let metrics = &((*(*self.face).glyph).metrics);
            (metrics.height >> 6) as u32
        }
    }

    pub fn em(&self) -> u16 {
        unsafe { (*(*self.face).size).metrics.x_ppem as u16 }
    }

    pub fn ascender(&self) -> i32 {
        unsafe { (*(*self.face).size).metrics.ascender as i32 / 64 }
    }

    pub fn descender(&self) -> i32 {
        unsafe { (*(*self.face).size).metrics.descender as i32 / 64 }
    }

    pub fn line_height(&self) -> i32 {
        unsafe { (*(*self.face).size).metrics.height as i32 / 64 }
    }
}

#[derive(Debug, Copy, Clone)]
struct GlyphPlan {
    codepoint: u32,
    cluster: usize,
    offset: Point,
    advance: Point,
}

#[derive(Debug, Clone)]
pub struct RenderPlan {
    pub width: i32,
    scripts: FxHashMap<usize, HbScript>,
    glyphs: Vec<GlyphPlan>,
}

impl Default for RenderPlan {
    fn default() -> RenderPlan {
        RenderPlan {
            width: 0,
            scripts: FxHashMap::default(),
            glyphs: Vec::new(),
        }
    }
}

impl RenderPlan {
    pub fn scale(&self, scale: f32) -> RenderPlan {
        let width = (scale * self.width as f32) as i32;
        let scripts = self.scripts.clone();
        let glyphs = self
            .glyphs
            .iter()
            .map(|gp| GlyphPlan {
                offset: Point::from(scale * Vec2::from(gp.offset)),
                advance: Point::from(scale * Vec2::from(gp.advance)),
                ..*gp
            })
            .collect();
        RenderPlan {
            width,
            scripts,
            glyphs,
        }
    }

    pub fn space_out(&mut self, letter_spacing: i32) {
        if letter_spacing == 0 {
            return;
        }

        if let Some((_, start)) = self.glyphs.split_last_mut() {
            let len = start.len() as i32;
            for glyph in start {
                glyph.advance.x += letter_spacing;
            }
            self.width += len * letter_spacing;
        }
    }

    pub fn split_off(&mut self, index: usize, width: i32) -> RenderPlan {
        let mut next_scripts = FxHashMap::default();
        if !self.scripts.is_empty() {
            for i in index..self.glyphs.len() {
                self.scripts
                    .remove_entry(&i)
                    .map(|(k, v)| next_scripts.insert(k - index, v));
            }
        }
        let next_glyphs = self.glyphs.split_off(index);
        let next_width = self.width - width;
        self.width = width;
        RenderPlan {
            width: next_width,
            scripts: next_scripts,
            glyphs: next_glyphs,
        }
    }

    pub fn index_from_advance(&self, advance: i32) -> usize {
        let mut sum = 0;
        let mut index = 0;
        while index < self.glyphs.len() {
            let gad = self.glyph_advance(index);
            sum += gad;
            if sum > advance {
                if sum - advance < advance - sum + gad {
                    index += 1;
                }
                break;
            }
            index += 1;
        }
        index
    }

    pub fn append(&mut self, other: &mut Self) {
        let next_index = self.glyphs.len();
        self.scripts
            .extend(other.scripts.iter().map(|(k, v)| (next_index + k, *v)));
        self.glyphs.append(&mut other.glyphs);
        self.width += other.width;
    }

    pub fn total_advance(&self, index: usize) -> i32 {
        self.glyphs.iter().take(index).map(|g| g.advance.x).sum()
    }

    #[inline]
    pub fn glyph_advance(&self, index: usize) -> i32 {
        self.glyphs[index].advance.x
    }
}

impl Drop for FontLibrary {
    fn drop(&mut self) {
        unsafe {
            FT_Done_FreeType(self.0);
        }
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            FT_Done_Face(self.face);
            if !self.font.is_null() {
                hb_font_destroy(self.font);
            }
        }
    }
}

#[inline]
const fn tag(c1: u8, c2: u8, c3: u8, c4: u8) -> u32 {
    u32::from_be_bytes([c1, c2, c3, c4])
}

#[derive(Error, Debug)]
enum FreetypeError {
    #[error("Unknown error with code {0}.")]
    UnknownError(FtError),

    #[error("Cannot open resource.")]
    CannotOpenResource,

    #[error("Unknown file format.")]
    UnknownFileFormat,

    #[error("Broken file.")]
    InvalidFileFormat,

    #[error("Invalid FreeType version.")]
    InvalidVersion,

    #[error("Module version is too low.")]
    LowerModuleVersion,

    #[error("Invalid argument.")]
    InvalidArgument,

    #[error("Unimplemented feature.")]
    UnimplementedFeature,

    #[error("Broken table.")]
    InvalidTable,

    #[error("Broken offset within table.")]
    InvalidOffset,

    #[error("Array allocation size too large.")]
    ArrayTooLarge,

    #[error("Missing module.")]
    MissingModule,

    #[error("Missing property.")]
    MissingProperty,

    #[error("Invalid glyph index.")]
    InvalidGlyphIndex,

    #[error("Invalid character code.")]
    InvalidCharacterCode,

    #[error("Unsupported glyph image format.")]
    InvalidGlyphFormat,

    #[error("Cannot render this glyph format.")]
    CannotRenderGlyph,

    #[error("Invalid outline.")]
    InvalidOutline,

    #[error("Invalid composite glyph.")]
    InvalidComposite,

    #[error("Too many hints.")]
    TooManyHints,

    #[error("Invalid pixel size.")]
    InvalidPixelSize,

    #[error("Invalid object handle.")]
    InvalidHandle,

    #[error("Invalid library handle.")]
    InvalidLibraryHandle,

    #[error("Invalid module handle.")]
    InvalidDriverHandle,

    #[error("Invalid face handle.")]
    InvalidFaceHandle,

    #[error("Invalid size handle.")]
    InvalidSizeHandle,

    #[error("Invalid glyph slot handle.")]
    InvalidSlotHandle,

    #[error("Invalid charmap handle.")]
    InvalidCharMapHandle,

    #[error("Invalid cache manager handle.")]
    InvalidCacheHandle,

    #[error("Invalid stream handle.")]
    InvalidStreamHandle,

    #[error("Too many modules.")]
    TooManyDrivers,

    #[error("Too many extensions.")]
    TooManyExtensions,

    #[error("Out of memory.")]
    OutOfMemory,

    #[error("Unlisted object.")]
    UnlistedObject,

    #[error("Cannot open stream.")]
    CannotOpenStream,

    #[error("Invalid stream seek.")]
    InvalidStreamSeek,

    #[error("Invalid stream skip.")]
    InvalidStreamSkip,

    #[error("Invalid stream read.")]
    InvalidStreamRead,

    #[error("Invalid stream operation.")]
    InvalidStreamOperation,

    #[error("Invalid frame operation.")]
    InvalidFrameOperation,

    #[error("Nested frame access.")]
    NestedFrameAccess,

    #[error("Invalid frame read.")]
    InvalidFrameRead,

    #[error("Raster uninitialized.")]
    RasterUninitialized,

    #[error("Raster corrupted.")]
    RasterCorrupted,

    #[error("Raster overflow.")]
    RasterOverflow,

    #[error("Negative height while rastering.")]
    RasterNegativeHeight,

    #[error("Too many registered caches.")]
    TooManyCaches,

    #[error("Invalid opcode.")]
    InvalidOpcode,

    #[error("Too few arguments.")]
    TooFewArguments,

    #[error("Stack overflow.")]
    StackOverflow,

    #[error("Code overflow.")]
    CodeOverflow,

    #[error("Bad argument.")]
    BadArgument,

    #[error("Division by zero.")]
    DivideByZero,

    #[error("Invalid reference.")]
    InvalidReference,

    #[error("Found debug opcode.")]
    DebugOpCode,

    #[error("Found ENDF opcode in execution stream.")]
    ENDFInExecStream,

    #[error("Nested DEFS.")]
    NestedDEFS,

    #[error("Invalid code range.")]
    InvalidCodeRange,

    #[error("Execution context too long.")]
    ExecutionTooLong,

    #[error("Too many function definitions.")]
    TooManyFunctionDefs,

    #[error("Too many instruction definitions.")]
    TooManyInstructionDefs,

    #[error("SFNT font table missing.")]
    TableMissing,

    #[error("Horizontal header (hhea) table missing.")]
    HorizHeaderMissing,

    #[error("Locations (loca) table missing.")]
    LocationsMissing,

    #[error("Name table missing.")]
    NameTableMissing,

    #[error("Character map (cmap) table missing.")]
    CMapTableMissing,

    #[error("Horizontal metrics (hmtx) table missing.")]
    HmtxTableMissing,

    #[error("PostScript (post) table missing.")]
    PostTableMissing,

    #[error("Invalid horizontal metrics.")]
    InvalidHorizMetrics,

    #[error("Invalid character map (cmap) format.")]
    InvalidCharMapFormat,

    #[error("Invalid ppem value.")]
    InvalidPPem,

    #[error("Invalid vertical metrics.")]
    InvalidVertMetrics,

    #[error("Could not find context.")]
    CouldNotFindContext,

    #[error("Invalid PostScript (post) table format.")]
    InvalidPostTableFormat,

    #[error("Invalid PostScript (post) table.")]
    InvalidPostTable,

    #[error("Found FDEF or IDEF opcode in glyf bytecode.")]
    DEFInGlyfBytecode,

    #[error("Missing bitmap in strike.")]
    MissingBitmap,

    #[error("Opcode syntax error.")]
    SyntaxError,

    #[error("Argument stack underflow.")]
    StackUnderflow,

    #[error("Ignore.")]
    Ignore,

    #[error("No Unicode glyph name found.")]
    NoUnicodeGlyphName,

    #[error("Glyph too big for hinting.")]
    GlyphTooBig,

    #[error("`STARTFONT' field missing.")]
    MissingStartfontField,

    #[error("`FONT' field missing.")]
    MissingFontField,

    #[error("`SIZE' field missing.")]
    MissingSizeField,

    #[error("`FONTBOUNDINGBOX' field missing.")]
    MissingFontboundingboxField,

    #[error("`CHARS' field missing.")]
    MissingCharsField,

    #[error("`STARTCHAR' field missing.")]
    MissingStartcharField,

    #[error("`ENCODING' field missing.")]
    MissingEncodingField,

    #[error("`BBX' field missing.")]
    MissingBbxField,

    #[error("`BBX' too big.")]
    BbxTooBig,

    #[error("Font header corrupted or missing fields.")]
    CorruptedFontHeader,

    #[error("Font glyphs corrupted or missing fields.")]
    CorruptedFontGlyphs,
}

impl From<FtError> for FreetypeError {
    fn from(code: FtError) -> FreetypeError {
        match code {
            0x01 => FreetypeError::CannotOpenResource,
            0x02 => FreetypeError::UnknownFileFormat,
            0x03 => FreetypeError::InvalidFileFormat,
            0x04 => FreetypeError::InvalidVersion,
            0x05 => FreetypeError::LowerModuleVersion,
            0x06 => FreetypeError::InvalidArgument,
            0x07 => FreetypeError::UnimplementedFeature,
            0x08 => FreetypeError::InvalidTable,
            0x09 => FreetypeError::InvalidOffset,
            0x0A => FreetypeError::ArrayTooLarge,
            0x0B => FreetypeError::MissingModule,
            0x0C => FreetypeError::MissingProperty,
            0x10 => FreetypeError::InvalidGlyphIndex,
            0x11 => FreetypeError::InvalidCharacterCode,
            0x12 => FreetypeError::InvalidGlyphFormat,
            0x13 => FreetypeError::CannotRenderGlyph,
            0x14 => FreetypeError::InvalidOutline,
            0x15 => FreetypeError::InvalidComposite,
            0x16 => FreetypeError::TooManyHints,
            0x17 => FreetypeError::InvalidPixelSize,
            0x20 => FreetypeError::InvalidHandle,
            0x21 => FreetypeError::InvalidLibraryHandle,
            0x22 => FreetypeError::InvalidDriverHandle,
            0x23 => FreetypeError::InvalidFaceHandle,
            0x24 => FreetypeError::InvalidSizeHandle,
            0x25 => FreetypeError::InvalidSlotHandle,
            0x26 => FreetypeError::InvalidCharMapHandle,
            0x27 => FreetypeError::InvalidCacheHandle,
            0x28 => FreetypeError::InvalidStreamHandle,
            0x30 => FreetypeError::TooManyDrivers,
            0x31 => FreetypeError::TooManyExtensions,
            0x40 => FreetypeError::OutOfMemory,
            0x41 => FreetypeError::UnlistedObject,
            0x51 => FreetypeError::CannotOpenStream,
            0x52 => FreetypeError::InvalidStreamSeek,
            0x53 => FreetypeError::InvalidStreamSkip,
            0x54 => FreetypeError::InvalidStreamRead,
            0x55 => FreetypeError::InvalidStreamOperation,
            0x56 => FreetypeError::InvalidFrameOperation,
            0x57 => FreetypeError::NestedFrameAccess,
            0x58 => FreetypeError::InvalidFrameRead,
            0x60 => FreetypeError::RasterUninitialized,
            0x61 => FreetypeError::RasterCorrupted,
            0x62 => FreetypeError::RasterOverflow,
            0x63 => FreetypeError::RasterNegativeHeight,
            0x70 => FreetypeError::TooManyCaches,
            0x80 => FreetypeError::InvalidOpcode,
            0x81 => FreetypeError::TooFewArguments,
            0x82 => FreetypeError::StackOverflow,
            0x83 => FreetypeError::CodeOverflow,
            0x84 => FreetypeError::BadArgument,
            0x85 => FreetypeError::DivideByZero,
            0x86 => FreetypeError::InvalidReference,
            0x87 => FreetypeError::DebugOpCode,
            0x88 => FreetypeError::ENDFInExecStream,
            0x89 => FreetypeError::NestedDEFS,
            0x8A => FreetypeError::InvalidCodeRange,
            0x8B => FreetypeError::ExecutionTooLong,
            0x8C => FreetypeError::TooManyFunctionDefs,
            0x8D => FreetypeError::TooManyInstructionDefs,
            0x8E => FreetypeError::TableMissing,
            0x8F => FreetypeError::HorizHeaderMissing,
            0x90 => FreetypeError::LocationsMissing,
            0x91 => FreetypeError::NameTableMissing,
            0x92 => FreetypeError::CMapTableMissing,
            0x93 => FreetypeError::HmtxTableMissing,
            0x94 => FreetypeError::PostTableMissing,
            0x95 => FreetypeError::InvalidHorizMetrics,
            0x96 => FreetypeError::InvalidCharMapFormat,
            0x97 => FreetypeError::InvalidPPem,
            0x98 => FreetypeError::InvalidVertMetrics,
            0x99 => FreetypeError::CouldNotFindContext,
            0x9A => FreetypeError::InvalidPostTableFormat,
            0x9B => FreetypeError::InvalidPostTable,
            0x9C => FreetypeError::DEFInGlyfBytecode,
            0x9D => FreetypeError::MissingBitmap,
            0xA0 => FreetypeError::SyntaxError,
            0xA1 => FreetypeError::StackUnderflow,
            0xA2 => FreetypeError::Ignore,
            0xA3 => FreetypeError::NoUnicodeGlyphName,
            0xA4 => FreetypeError::GlyphTooBig,
            0xB0 => FreetypeError::MissingStartfontField,
            0xB1 => FreetypeError::MissingFontField,
            0xB2 => FreetypeError::MissingSizeField,
            0xB3 => FreetypeError::MissingFontboundingboxField,
            0xB4 => FreetypeError::MissingCharsField,
            0xB5 => FreetypeError::MissingStartcharField,
            0xB6 => FreetypeError::MissingEncodingField,
            0xB7 => FreetypeError::MissingBbxField,
            0xB8 => FreetypeError::BbxTooBig,
            0xB9 => FreetypeError::CorruptedFontHeader,
            0xBA => FreetypeError::CorruptedFontGlyphs,
            _ => FreetypeError::UnknownError(code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_fonts_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fonts")
    }

    /// Fail loudly when the bundled fonts are missing: CI restores `fonts/`, so
    /// a silent skip would hide a broken restore.
    fn assert_bundled_fonts_present(fonts: &Path) {
        let required_fonts = ["Libron-Regular.ttf", "Cormorant-Regular.ttf"];
        for font in required_fonts {
            let path = fonts.join(font);
            assert!(
                path.exists(),
                "bundled font {} is missing; CI restores fonts/",
                path.display()
            );
        }
    }

    #[test]
    fn from_name_in_paths_finds_family_in_later_path() {
        let fonts = workspace_fonts_dir();
        assert_bundled_fonts_present(&fonts);
        let empty = tempfile::tempdir().unwrap();
        let family = FontFamily::from_name_in_paths("Libron", &[empty.path(), fonts.as_path()])
            .expect("Libron must be found in the later search path");
        assert_eq!(family.faces[0].font.family_name(), Some("Libron"));
        assert_eq!(family.faces[1].font.family_name(), Some("Libron"));
    }

    #[test]
    fn from_name_in_paths_errors_when_paths_empty() {
        let result = FontFamily::from_name_in_paths("Libron", &[] as &[&Path]);
        let err = result.err().expect("empty search paths must error");
        assert_eq!(err.to_string(), "no font search paths provided");
    }

    #[test]
    fn from_name_delegates_to_from_name_in_paths() {
        let fonts = workspace_fonts_dir();
        assert_bundled_fonts_present(&fonts);
        let family = FontFamily::from_name("Libron", &fonts).expect("from_name must find Libron");
        assert_eq!(family.faces[0].font.family_name(), Some("Libron"));
    }

    #[test]
    fn configure_affects_variable_weight() {
        let fonts = workspace_fonts_dir();
        assert_bundled_fonts_present(&fonts);
        let mut family =
            FontFamily::from_name("Cormorant", &fonts).expect("from_name must find Cormorant");
        let face = &mut family.faces[0];
        let font = &mut face.font;
        let spec_light = FontSpec {
            weight: FontWeight::new(300.0).unwrap(),
            ..Default::default()
        };
        let spec_normal = FontSpec {
            weight: FontWeight::NORMAL,
            ..Default::default()
        };
        let spec_bold = FontSpec {
            weight: FontWeight::BOLD,
            ..Default::default()
        };
        let text = "abcdefghijklmnopqrstuvwxyz";
        font.configure(spec_light, 300);
        let width_light = font.plan(text, None, None).width;
        assert!(width_light > 0);
        font.configure(spec_normal, 300);
        let width_normal = font.plan(text, None, None).width;
        assert!(width_normal > width_light);
        font.configure(spec_bold, 300);
        let width_bold = font.plan(text, None, None).width;
        assert!(width_bold > width_normal);
    }
}
