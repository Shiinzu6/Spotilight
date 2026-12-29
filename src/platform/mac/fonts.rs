//! Police de macOS, choisie par CoreText.
pub struct System {
    pub name: &'static str,
    pub regular: &'static str,
    pub semibold: &'static str,
    pub black: &'static str,
}
pub const SYSTEM: System = System {
    name: "San Francisco",
    regular: "San Francisco",
    semibold: "San Francisco",
    black: "San Francisco",
};
