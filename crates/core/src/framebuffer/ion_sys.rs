//! ION memory allocator declarations.
//!
//! Generated from FBInk's `ion-kobo.h` by the `ion` unit of the build-deps bindings; the `ION_IOC_*`
//! request numbers are evaluated by clang from the header.
#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

use nix::ioctl_readwrite_bad;

include!(concat!(env!("OUT_DIR"), "/ion.rs"));

ioctl_readwrite_bad!(ion_alloc, ION_IOC_ALLOC, ion_allocation_data);
ioctl_readwrite_bad!(ion_free, ION_IOC_FREE, ion_handle_data);
ioctl_readwrite_bad!(ion_map, ION_IOC_MAP, ion_fd_data);
