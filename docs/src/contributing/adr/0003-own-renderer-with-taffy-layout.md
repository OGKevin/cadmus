
# 0003: Keep our own renderer and use Taffy only for layout

| Status   | Date       |
| -------- | ---------- |
| accepted | 2026-12-07 |

Cadmus UI components keep the existing renderer: our own widget tree, the
`RenderQueue` with its per-rectangle e-ink `UpdateMode`, framebuffer drawing, and
freetype/harfbuzz text. The Taffy crate is used only to compute child rectangles,
from flexbox (and later grid) styles. We did not adopt a full UI framework,
because each one we considered takes over something that e-ink refresh quality and
our main loop depend on.

Taffy is built with `default-features = false`. A feature is enabled only by the
PR that first needs it.

## Considered options

- **Slint.** We built the settings editor and the startup screen with it in
  [PR #1096](https://github.com/OGKevin/cadmus/pull/1096). These are the results of
  that work, not general statements about Slint. To run it inside our main loop we
  needed a custom platform, a session that stays on the thread polling the view
  tree, a detached task to wake its timers, and a Slint-only global event. It loads
  our font files but renders text through its own font stack, not ours. It also
  brought a second coordinate system (logical pixels alongside physical pixels), so
  hairlines and borders need lengths converted to whole physical pixels to avoid
  uneven strokes.
- **Dioxus with a
  [custom renderer](https://dioxuslabs.com/learn/0.7/guides/depth/custom_renderer).**
  Dioxus would own the component tree, the diffing and the event system, and our
  renderer would apply its changes to a second tree of our own. We would still
  have to write layout, text and e-ink drawing ourselves. Taffy, the layout engine
  from the same project, gives us the part we were missing without replacing our
  tree or our event handling. We did not prototype this option.
- **iced, egui, xilem.** Each owns its event loop and targets the GPU or
  immediate-mode redraws of the whole frame, which fits poorly with partial e-ink
  refresh.
- **morphorm.** Its layout model is smaller and closer to what we need. But it
  requires us to implement its node, cache and style-store traits on a homogeneous
  node type.
- **A hand-rolled layout.** It would give us no grid layout and no specification
  to point to when behaviour is unclear, and every edge case would be ours to
  maintain.

## Consequences

- Layout follows CSS flexbox and grid semantics, so contributors can use what they
  already know from CSS.
- Text is measured with our own font stack, through Taffy's measure callback.
- Reversing this decision means rewriting the `style()` of every component, not
  its rendering or its event handling.
- The [UI guide](../ui.md) explains how components use the layout.
