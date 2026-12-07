# Keep our own renderer; use Taffy only for layout

Cadmus UI components keep the existing renderer: our own widget tree, the `RenderQueue` with its per-rectangle e-ink `UpdateMode`, framebuffer drawing, and freetype/harfbuzz text. The Taffy crate is used only to compute child rectangles, from flexbox (and later grid) styles. We did not adopt a full UI framework, because each one we evaluated took over something that e-ink refresh quality and our main loop depend on.

Taffy is built with `default-features = false`. A feature is enabled only by the PR that first needs it.

## Considered Options

- **Slint.** We prototyped this in the `plato-slint` checkout. To run it inside our main loop we needed a custom platform, a thread-local session, a detached task to wake its timers, and a Slint-only global event. It renders text through its own font stack, not ours. It also brought a second coordinate system (logical dp alongside physical pixels), and the mismatch between the two produced hairline and border bugs.
- **iced, egui, xilem.** Each owns its event loop and targets the GPU or immediate-mode redraws of the whole frame, which fits poorly with partial e-ink refresh.
- **morphorm.** Its layout model is smaller and closer to what we need. But it requires us to implement its node, cache and style-store traits on a homogeneous node type, and it is effectively maintained by one person.
- **A hand-rolled layout.** It would give us no grid layout and no specification to point to when behaviour is unclear, and every edge case would be ours to maintain.

## Consequences

- Layout follows CSS flexbox and grid semantics, so contributors can use what they already know from CSS.
- Text is measured with our own font stack, through Taffy's measure callback.
- Reversing this decision means rewriting the `style()` of every component, not its rendering or its event handling.
- Design details are in `openspec/changes/component-ui/design.md`.
