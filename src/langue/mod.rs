//! Langue de l'interface. Le français écrit dans le code sert de clé.
//!
//! - `tr("…")` traduit un texte, `trf!("… {n} …", n = 3)` un texte à trous.
//! - `trc("contexte|…")` distingue deux sens du même mot français.
//! - `a_traduire("…")` marque une constante, à passer dans `tr` à l'affichage.
//!
//! Ajouter une langue : copier `en.rs`, traduire la seconde colonne, puis
//! ajouter la variante à `Langue`, à `TOUTES` et aux `match` de ce fichier.
//! Les tests signalent chaque texte oublié.
//! Les données de Spotify ne passent jamais par ici.
use std::{
    borrow::Cow,
    collections::HashMap,
    fmt::{Display, Write},
    sync::{
        atomic::{AtomicU8, Ordering},
        OnceLock,
    },
};
mod en;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Langue {
    Francais,
    Anglais,
}
use Langue::*;

type Textes = HashMap<&'static str, &'static str>;
impl Langue {
    pub const TOUTES: [Self; 2] = [Francais, Anglais];
    /// Code ISO 639-1, aussi enregistré dans les réglages.
    pub const fn code(self) -> &'static str {
        match self {
            Francais => "fr",
            Anglais => "en",
        }
    }
    /// Chaque langue garde son propre nom dans la liste.
    pub const fn nom(self) -> &'static str {
        match self {
            Francais => "Français",
            Anglais => "English",
        }
    }
    fn textes(self) -> Option<&'static Textes> {
        static EN: OnceLock<Textes> = OnceLock::new();
        let (table, source) = match self {
            Francais => return None,
            Anglais => (&EN, en::TEXTES),
        };
        Some(table.get_or_init(|| source.iter().copied().collect()))
    }
    fn texte(self, cle: &'static str) -> &'static str {
        self.textes()
            .and_then(|t| t.get(cle).copied())
            .unwrap_or_else(|| sans_contexte(cle))
    }
    /// « fr-CA » donne le français. Une langue inconnue donne l'anglais.
    fn du_systeme(code: Option<&str>) -> Self {
        let code = code.unwrap_or_default().to_ascii_lowercase();
        let base = code.split(['-', '_']).next().unwrap_or_default();
        Self::TOUTES
            .into_iter()
            .find(|l| l.code() == base)
            .unwrap_or(Anglais)
    }
}

/// Réglage de l'utilisateur. `None` suit la langue du système.
pub type Choix = Option<Langue>;
pub fn code(choix: Choix) -> &'static str {
    choix.map_or("auto", Langue::code)
}
pub fn choix(code: Option<&str>) -> Choix {
    Langue::TOUTES.into_iter().find(|l| Some(l.code()) == code)
}
pub fn nom(choix: Choix) -> &'static str {
    choix.map_or_else(|| tr("Automatique"), Langue::nom)
}
/// Choix voisin dans la liste Automatique, Français, English.
pub fn voisin(choix: Choix, delta: i32) -> Choix {
    let n = Langue::TOUTES.len() as i32 + 1;
    let i = choix.map_or(0, |l| l as i32 + 1);
    match (i + delta).rem_euclid(n) {
        0 => None,
        i => Some(Langue::TOUTES[i as usize - 1]),
    }
}

// Partagée par tous les fils : les fils de réseau écrivent aussi des messages.
const INCONNUE: u8 = u8::MAX;
static ACTIVE: AtomicU8 = AtomicU8::new(INCONNUE);
#[cfg(test)]
thread_local! {
    /// Les tests tournent en parallèle : chacun peut changer la sienne.
    static ESSAI: std::cell::Cell<Option<Langue>> = const { std::cell::Cell::new(None) };
}

pub fn actuelle() -> Langue {
    #[cfg(test)]
    if let Some(l) = ESSAI.get() {
        return l;
    }
    match ACTIVE.load(Ordering::Relaxed) {
        INCONNUE => {
            let l = systeme();
            ACTIVE.store(l as u8, Ordering::Relaxed);
            l
        }
        i => Langue::TOUTES[i as usize],
    }
}
pub fn choisir(choix: Choix) {
    let l = choix.unwrap_or_else(systeme);
    #[cfg(test)]
    ESSAI.set(Some(l));
    #[cfg(not(test))]
    ACTIVE.store(l as u8, Ordering::Relaxed);
}
/// Les tests partent du français, ou de `SILLAGE_LANGUE` pour les captures.
#[cfg(test)]
fn systeme() -> Langue {
    choix(std::env::var("SILLAGE_LANGUE").ok().as_deref()).unwrap_or(Francais)
}
#[cfg(not(test))]
fn systeme() -> Langue {
    Langue::du_systeme(crate::platform::langue::systeme().as_deref())
}

pub fn tr(cle: &'static str) -> &'static str {
    actuelle().texte(cle)
}
/// Clé « contexte|texte », pour un mot français à plusieurs traductions.
pub fn trc(cle: &'static str) -> &'static str {
    tr(cle)
}
fn sans_contexte(cle: &'static str) -> &'static str {
    cle.split_once('|').map_or(cle, |(_, texte)| texte)
}
pub const fn a_traduire(cle: &'static str) -> &'static str {
    cle
}
/// Remplace chaque `{nom}` en une passe : une valeur n'est jamais relue.
pub fn remplir(modele: &str, valeurs: &[(&str, &dyn Display)]) -> String {
    let mut sortie = String::with_capacity(modele.len() + 16);
    let mut reste = modele;
    while let Some((avant, suite)) = reste.split_once('{') {
        sortie.push_str(avant);
        let Some((nom, apres)) = suite.split_once('}') else {
            break;
        };
        if let Some((_, valeur)) = valeurs.iter().find(|(n, _)| *n == nom) {
            let _ = write!(sortie, "{valeur}");
        }
        reste = apres;
    }
    sortie.push_str(reste);
    sortie
}
macro_rules! trf {
    ($cle:expr $(, $nom:ident = $valeur:expr)+ $(,)?) => {
        $crate::langue::remplir(
            $crate::langue::tr($cle),
            &[$((stringify!($nom), &$valeur as &dyn std::fmt::Display)),+],
        )
    };
}

/// Reconnaît un message quelle que soit la langue où il a été écrit.
pub fn est(message: &str, cle: &'static str) -> bool {
    Langue::TOUTES.iter().any(|l| l.texte(cle) == message)
}
/// Comme `est`, pour un texte à trous.
pub fn est_rempli(message: &str, cle: &'static str, valeurs: &[(&str, &dyn Display)]) -> bool {
    Langue::TOUTES
        .iter()
        .any(|l| remplir(l.texte(cle), valeurs) == message)
}
/// Passe un message de l'app déjà affiché dans la langue actuelle.
/// À réserver aux messages de l'app, jamais aux données de Spotify.
pub fn relire(message: &str) -> Option<&'static str> {
    if message.is_empty() {
        return None;
    }
    let (cle, _) = en::TEXTES.iter().find(|(cle, _)| est(message, cle))?;
    Some(tr(cle))
}

/// Accord avec un nombre : zéro est singulier en français, pluriel en anglais.
pub fn singulier(n: usize) -> bool {
    match actuelle() {
        Francais => n <= 1,
        Anglais => n == 1,
    }
}
pub fn titres(n: usize) -> String {
    if singulier(n) {
        trf!("{n} titre", n = n)
    } else {
        trf!("{n} titres", n = n)
    }
}
/// Nombre de titres d'une playlist, conservé en français dans le cache.
pub fn contenu(album: &str) -> Cow<'_, str> {
    match album.split_once(' ') {
        Some((n, "titre" | "titres")) if actuelle() != Francais => {
            n.parse().map_or(Cow::Borrowed(album), |n| titres(n).into())
        }
        _ => Cow::Borrowed(album),
    }
}

#[cfg(test)]
mod tests;
