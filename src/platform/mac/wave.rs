//! Niveau global de Soloist, lu dans le même tap que les basses.
pub fn level(pid: u32) -> f32 {
    super::tap::peak(pid)
}
