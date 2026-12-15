//! Platform-neutral touch protocol selection.

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum TouchProto {
    Single,
    MultiA,
    /// Pressure won't indicate a finger release.
    MultiB,
    MultiC,
}
