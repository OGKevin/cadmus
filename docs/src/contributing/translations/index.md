# Translations

## Help translate on Crowdin

Translate Cadmus on [Crowdin](https://crowdin.com/project/cadmus). There you
can translate:

- the app UI (buttons, menus, settings);
- the user guide;
- the website (landing page, navigation, footer, and Companion pages).

Contributor pages and investigations are English only.

## What to leave alone

Keep these exactly as they are in the English text:

- callout markers such as `[!NOTE]` and `[!WARNING]`;
- code blocks and inline code;
- link addresses and image paths (translate the visible link text);
- placeholders such as `{ $name }` in the app and `{name}` on the website.

## What happens after you translate

Crowdin changes arrive in an automated pull request; guide and website
translations appear on the site after it is merged, and app translations arrive
with the next build or release. Text without a translation shows in English.

Please use Crowdin instead of pull requests for translations. If a hand edit to
a translation file is merged, it is sent to Crowdin as well.

To change English text or the translation setup, see
[For developers](developers.md).
