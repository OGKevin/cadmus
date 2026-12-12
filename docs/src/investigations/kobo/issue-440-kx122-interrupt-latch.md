<!-- i18n:skip-start -->

# kx122 interrupt latch after deep sleep

Research for [#440](https://github.com/OGKevin/cadmus/issues/440): rotation
stops after a sleep/wake cycle on Kobo devices with the kx122 accelerometer.

## Summary

The kx122 INT1 pin is active-low and wired to an edge-triggered interrupt. The
vendor driver treats the first interrupt after every resume as spurious: it
returns without reading `INT_REL` (`0x17`). When that skipped interrupt carries
a tilt source (`INS2.TPS`), `STAT.INT` stays set and the pin stays asserted.
Because the line is edge-triggered, no further rotation interrupts arrive.

The sensor itself keeps working; only the latch is stuck. Cadmus recovers it
from userspace by reading `INT_REL` after confirming that the driver is not
handling the event.

## Device path

- Sensor: kx122 at I2C `2-001e`, input `event2` (`kx122-accel`), IRQ 45,
  gpio-413 `kx122_int1`.
- Rotation events arrive through gpio_keys on `event0` (`code=3`, values 23
  Down / 24 Up / 25 Right / 26 Left / 28 FaceUp), then
  `handle_gyro` emits `RotateScreen`.
- The driver's normal IRQ path reads `INS2`, reports `[KX122][<state>]` through
  gpio_keys, and reads `INT_REL`. The Kobo kernel patches a
  `skip first interrupt after power on` branch that returns without reading
  `INT_REL`; that string is absent from the public Rohm source.

## Observed evidence

| State                  | IRQ 45 | STAT `0x15` | INS2 `0x13` | gpio-413 | Kernel                                 |
| ---------------------- | ------ | ----------- | ----------- | -------- | -------------------------------------- |
| Healthy                | 41     | `0x00`      | `0x00`      | hi       | normal rotation events                 |
| Stuck after resume     | 42     | `0x10`      | `0x01`      | lo       | no kx122 lines since the last resume   |
| After `INT_REL` read   | 42     | `0x00`      | `0x00`      | hi       | no new edge needed                     |
| Rotation after release | 55     | `0x00`      | `0x00`      | hi       | `[KX122][DOWN State]`, `code=3 val=23` |

Sensor outputs stayed valid while stuck (`ZOUT` about `-16727`, roughly `-1 g`),
and the configuration was intact: `WHO_AM_I` `0x1b`, `CNTL1` `0x81`, `CNTL2`
`0x3f`, `INC1` `0x20`, `INC2` `0x3f`.

The discriminator is not the driver's `skip first interrupt after power on`
message itself; healthy resume cycles print it too. It is whether the skipped
interrupt had `INS2.TPS` set. Movement **during** sleep is the reliable trigger;
merely waking while tilted is not.

## Manual reproduction

1. Put the device to sleep normally.
2. While the screen is off, rotate the device 90 degrees.
3. Wake it. If rotation does not respond, the latch is stuck.
4. Optional diagnostics: `i2cget -f -y 2 0x1e 0x15` returns `0x10`,
   `i2cget -f -y 2 0x1e 0x13` returns `0x01`, and `dmesg` shows
   `skip first interrupt after power on`.
5. Reading `INT_REL` once (`i2cget -f -y 2 0x1e 0x17`) clears the latch;
   rotation works again.

## Upstream references

- [kx122 driver](https://github.com/RohmSemiconductor/Linux-Kernel-Input-Drivers/blob/master/driver/kx122/kx122.c)
- [kx122 register map](https://github.com/RohmSemiconductor/Linux-Kernel-Input-Drivers/blob/master/driver/kx122/kx122_registers.h)
- [KX122-1037 datasheet](https://www.rohm.com/documents/11303/1178431/KX122-1037.pdf)

<!-- i18n:skip-end -->
