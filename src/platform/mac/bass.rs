//! Niveau des graves de Soloist, de 24 à 110 Hz.
pub fn level(pid: u32) -> f32 {
    super::tap::bass(pid)
}
/// Capture ouverte mais muette : l'autorisation manque.
pub fn refused() -> bool {
    super::tap::silent()
}
