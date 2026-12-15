<!-- i18n:skip-start -->

# Kobo suspend

Kobo hardware behaviour that affects the shared
[suspend orchestrator](../orchestrator.md).

## External power on MTK Kobos

Suspending on external power does not work on MediaTek-based Kobos (Libra
Colour, Clara BW, Clara Colour): it can break the display until a reboot. Cadmus
keeps these devices awake behind the sleep screen until the cable is removed.
See
[the investigation](../../../../investigations/kobo/mtk-suspend-on-external-power.md).

## `state-extended`

Writing `1` to `/sys/power/state-extended` prepares the hardware for sleep and
turns the touchscreen off; it does not put the device to sleep. Writing `0`
undoes it.

## Input after a wake

The touchscreen controller sends an empty frame after every resume. It is not
User activity, and neither is connecting a cable.

<!-- i18n:skip-end -->
