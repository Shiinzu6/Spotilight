//! Police de Windows.
pub struct System {
    pub name: &'static str,
    pub regular: &'static str,
    pub semibold: &'static str,
    pub black: &'static str,
}
pub const SYSTEM: System = System {
    name: "Segoe UI",
    regular: "Segoe UI",
    semibold: "Segoe UI Semibold",
    black: "Segoe UI Black",
};
