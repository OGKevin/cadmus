import { themeScriptSource } from "./source";

/**
 * Blocking inline script injected into <head> before hydration.
 *
 * Sets data-mode and the light/dark class on <html> from the saved choice or
 * system prefers-color-scheme, before paint, so Kumo's light-dark() tokens
 * never flash the wrong theme.
 */
export function ThemeScript() {
  return <script dangerouslySetInnerHTML={{ __html: themeScriptSource }} />;
}
