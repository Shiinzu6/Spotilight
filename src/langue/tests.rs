use super::*;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Jeton<'a> {
    Mot(&'a str),
    Signe(char),
    Texte(&'a str),
}
use Jeton::*;

/// Découpe assez fine du Rust pour isoler les textes, sans les commentaires.
fn jetons(source: &str) -> Vec<(usize, Jeton<'_>)> {
    let b = source.as_bytes();
    let (mut i, mut ligne) = (0, 1);
    let mut sortie = vec![];
    while i < b.len() {
        let debut = i;
        let suite = &source[i..];
        let jeton = if suite.starts_with("//") {
            i += suite.find('\n').unwrap_or(suite.len());
            None
        } else if suite.starts_with("/*") {
            i += suite.find("*/").map_or(suite.len(), |n| n + 2);
            None
        } else if let Some((ouvre, ferme)) = [("r#\"", "\"#"), ("r\"", "\"")]
            .into_iter()
            .find(|(o, _)| suite.starts_with(o))
        {
            let corps = &suite[ouvre.len()..];
            let fin = corps.find(ferme).unwrap();
            i += ouvre.len() + fin + ferme.len();
            Some(Texte(&corps[..fin]))
        } else if b[i] == b'"' {
            i += 1;
            while b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
            Some(Texte(&source[debut + 1..i - 1]))
        } else if b[i] == b'\'' {
            // Caractère, ou durée de vie si rien ne le ferme.
            let c = suite[1..].chars().next().unwrap();
            if c == '\\' {
                i += 3 + suite[3..].find('\'').unwrap() + 1;
            } else if suite[1 + c.len_utf8()..].starts_with('\'') {
                i += 2 + c.len_utf8();
            } else {
                i += 1;
            }
            None
        } else {
            let mot = suite
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(suite.len());
            if mot > 0 {
                i += mot;
                Some(Mot(&suite[..mot]))
            } else {
                let c = suite.chars().next().unwrap();
                i += c.len_utf8();
                (!c.is_whitespace()).then_some(Signe(c))
            }
        };
        if let Some(j) = jeton {
            sortie.push((ligne, j));
        }
        ligne += source[debut..i].matches('\n').count();
    }
    sortie
}

/// Indice qui suit l'élément commencé en `i`, clos par `;` ou une accolade.
fn fin_element(t: &[(usize, Jeton)], mut i: usize) -> usize {
    let mut niveau = 0;
    while i < t.len() {
        match t[i].1 {
            Signe('(' | '[' | '{') => niveau += 1,
            Signe(c @ (')' | ']' | '}')) => {
                niveau -= 1;
                if niveau == 0 && c == '}' {
                    return i + 1;
                }
            }
            Signe(';') if niveau == 0 => return i + 1,
            _ => {}
        }
        i += 1;
    }
    i
}

/// Éléments sans texte à traduire : (fichier, `fn` ou `const`).
const ELEMENTS: &[(&str, &str)] = &[
    // Noms inventés de la bibliothèque de démonstration.
    ("app.rs", "preview"),
    // Boutons cherchés dans Spotify Desktop, déjà donnés en deux langues.
    ("jam.rs", "START"),
    ("jam.rs", "CONNECT"),
    ("jam.rs", "CREATE"),
    ("jam.rs", "ACTIVE"),
    ("platform/mac/jam.rs", "active"),
    ("platform/mac/process.rs", "SUPPORT"),
];
/// Fichiers sans texte affiché : SQL, polices, pilotage de Spotify Desktop.
const FICHIERS: &[&str] = &[
    "film.rs",
    "likes_db.rs",
    "blend_cache.rs",
    "lrclib.rs",
    "fonts.rs",
    "platform/mac/fonts.rs",
    "platform/mac/text.rs",
    "platform/mac/glass.rs",
    "platform/mac/tap.rs",
    "platform/mac/http.rs",
    "platform/windows/fonts.rs",
    "platform/windows/jam.rs",
    "platform/windows/http.rs",
];
/// Noms propres et valeurs de données. « * » vaut pour tout le code.
const LIBRES: &[(&str, &str)] = &[
    ("*", "Spotilight"),
    ("*", "Sillage"),
    ("*", "Spotify"),
    ("*", "Google Cast"),
    ("*", "Spotify Connect"),
    ("*", "Spotilight · Soloist"),
    ("*", "Client ID  ••••  {}"),
    // Nom et type gardés dans le cache et comparés par le code.
    ("*", "Blend"),
    ("*", "Album"),
    ("*", "Single"),
    ("*", "Compilation"),
    // Forme du cache, lue par `langue::contenu`.
    ("catalog.rs", "1 titre"),
    ("catalog.rs", "{n} titres"),
    ("langue/mod.rs", "titre"),
    ("langue/mod.rs", "titres"),
    ("langue/mod.rs", "Français"),
    ("langue/mod.rs", "English"),
    // Démonstration.
    ("explore.rs", "© 2026 Studio Sillage"),
    ("explore.rs", "℗ 2026 Studio Sillage"),
    // Entrée du Trousseau, inchangée pour retrouver la session.
    (
        "platform/mac/secret.rs",
        "Spotilight · Bibliothèque Spotify",
    ),
    ("cast.rs", "cast group"),
    // Journal de Soloist, reconnu mais jamais affiché.
    ("engine.rs", "received addUser"),
    ("engine.rs", "Access denied from backend"),
    ("engine.rs", "login failed"),
    ("engine.rs", "Discovery is unavailable"),
    ("engine.rs", "another session is running"),
    ("engine.rs", "cannot lock data directory"),
    // Dossier temporaire.
    ("platform/mac/update.rs", "Spotilight-{:016x}"),
    ("platform/mac/window.rs", "Minimize"),
    ("platform/mac/window.rs", "None"),
    // Développement seulement.
    ("platform/mac/window.rs", "thread principal"),
    (
        "platform/mac/window.rs",
        "dessin µs : médiane {} p95 {} max {}",
    ),
    ("remote.rs", "only search jobs have a search key"),
];
/// Débuts des textes techniques longs.
const TECHNIQUES: &[&str] = &[
    "user-library-read ",
    "HTTP/1.1 200 OK",
    "Authorization: Bearer ",
    "#!/bin/sh",
    "i=0; while ",
    "read -r _; kill -9 ",
];
fn libre(fichier: &str, texte: &str) -> bool {
    LIBRES
        .iter()
        .any(|(f, t)| *t == texte && (*f == "*" || *f == fichier))
        || TECHNIQUES.iter().any(|t| texte.starts_with(t))
}

fn sources() -> Vec<(String, String)> {
    fn lire(racine: &Path, dir: &Path, sortie: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                // Le dictionnaire et ce test citent forcément du français.
                if !p.ends_with("langue") {
                    lire(racine, &p, sortie);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                let nom = p.strip_prefix(racine).unwrap().to_string_lossy();
                sortie.push((
                    nom.replace('\\', "/"),
                    std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n"),
                ));
            }
        }
    }
    let racine = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sortie = vec![(
        "langue/mod.rs".into(),
        std::fs::read_to_string(racine.join("langue/mod.rs")).unwrap(),
    )];
    lire(&racine, &racine, &mut sortie);
    sortie.sort();
    sortie
}

/// Textes du code hors tests : (ligne, texte, passe par la traduction).
fn textes(fichier: &str, source: &str) -> Vec<(usize, String, bool)> {
    let t = jetons(source);
    let mut sortie = vec![];
    let mut pile: Vec<bool> = vec![];
    let mut i = 0;
    while i < t.len() {
        // Attributs, puis éléments réservés aux tests.
        if t[i].1 == Signe('#') && t.get(i + 1).map(|x| x.1) == Some(Signe('[')) {
            let mut j = i + 2;
            let mut niveau = 1;
            while niveau > 0 {
                match t[j].1 {
                    Signe('[') => niveau += 1,
                    Signe(']') => niveau -= 1,
                    _ => {}
                }
                j += 1;
            }
            let essai = matches!(
                t[i + 2..j - 1].iter().map(|x| x.1).collect::<Vec<_>>()[..],
                [Mot("test")] | [Mot("cfg"), Signe('('), Mot("test"), Signe(')')]
            );
            i = if essai { fin_element(&t, j) } else { j };
            continue;
        }
        match t[i].1 {
            Mot("fn" | "const" | "static")
                if matches!(t.get(i + 1), Some((_, Mot(nom)))
                    if ELEMENTS.contains(&(fichier, nom))) =>
            {
                i = fin_element(&t, i);
                continue;
            }
            Signe('(') => {
                pile.push(i > 0 && matches!(t[i - 1].1, Mot("tr" | "trc" | "a_traduire")))
            }
            Signe('[' | '{') => pile.push(false),
            Signe(')' | ']' | '}') => {
                pile.pop();
            }
            Texte(brut) => {
                let modele = i > 2
                    && t[i - 1].1 == Signe('(')
                    && t[i - 2].1 == Signe('!')
                    && t[i - 3].1 == Mot("trf");
                let traduit = modele || pile.contains(&true);
                sortie.push((t[i].0, brut.replace("\\\"", "\""), traduit));
            }
            _ => {}
        }
        i += 1;
    }
    sortie
}

/// Texte probablement lu par quelqu'un : accent, phrase ou mot capitalisé.
fn visible(texte: &str) -> bool {
    const MOTS: &[&str] = &[
        "titre", "titres", "heure", "heures", "minute", "minutes", "jour", "jours", "seconde",
        "secondes", "sur", "de", "par", "et", "ou", "le", "la", "les", "appel", "appels",
    ];
    // Hors des trous « {…} » d'un format.
    let mut nu = String::new();
    let mut niveau = 0;
    for c in texte.chars() {
        match c {
            '{' => niveau += 1,
            '}' => niveau -= 1,
            _ if niveau == 0 => nu.push(c),
            _ => {}
        }
    }
    let nu = nu.trim();
    if nu
        .chars()
        .any(|c| "’«»…".contains(c) || (c.is_alphabetic() && !c.is_ascii()))
    {
        return true;
    }
    let mots: Vec<_> = nu.split_whitespace().collect();
    let lettres = |m: &&&str| {
        m.trim_end_matches(['.', ',', ':', '!', '?'])
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'-')
            && m.len() > 1
    };
    if mots.iter().filter(lettres).count() > 1 || mots.iter().any(|m| MOTS.contains(m)) {
        return true;
    }
    let [mot] = mots[..] else { return false };
    let mut c = mot.trim_end_matches(['.', ':', '!', '?']).chars();
    c.next().is_some_and(|c| c.is_ascii_uppercase())
        && mot.len() > 2
        && c.all(|c| c.is_ascii_lowercase() || c == '-')
}

#[test]
fn chaque_texte_affiche_passe_par_la_traduction() {
    let mut oublis = vec![];
    for (fichier, source) in sources() {
        if FICHIERS.contains(&fichier.as_str()) {
            continue;
        }
        for (ligne, texte, traduit) in textes(&fichier, &source) {
            if !traduit && visible(&texte) && !libre(&fichier, &texte) {
                oublis.push(format!("src/{fichier}:{ligne} {texte:?}"));
            }
        }
    }
    assert!(
        oublis.is_empty(),
        "Textes à passer dans tr, trf! ou a_traduire (ou à ajouter à LIBRES) :\n{}",
        oublis.join("\n")
    );
}

#[test]
fn chaque_langue_traduit_tout_le_code() {
    let cles: std::collections::BTreeSet<String> = sources()
        .iter()
        .flat_map(|(f, s)| textes(f, s))
        .filter_map(|(_, texte, traduit)| traduit.then_some(texte))
        .collect();
    assert!(cles.len() > 600, "{} textes trouvés", cles.len());
    for langue in Langue::TOUTES {
        let Some(textes) = langue.textes() else {
            continue;
        };
        let nom = langue.nom();
        let manque: Vec<_> = cles
            .iter()
            .filter(|c| textes.get(c.as_str()).is_none_or(|t| t.is_empty()))
            .collect();
        assert!(manque.is_empty(), "{nom}, à traduire : {manque:#?}");
        let mort: Vec<_> = textes.keys().filter(|c| !cles.contains(**c)).collect();
        assert!(mort.is_empty(), "{nom}, texte disparu du code : {mort:#?}");
        for (cle, texte) in textes {
            assert_eq!(trous(cle), trous(texte), "{nom} : {cle}");
        }
    }
    // Une ligne en double cacherait une traduction.
    assert_eq!(en::TEXTES.len(), Anglais.textes().unwrap().len());
}
fn trous(texte: &str) -> Vec<&str> {
    let mut noms: Vec<_> = texte
        .split('{')
        .skip(1)
        .map(|s| s.split_once('}').unwrap().0)
        .collect();
    noms.sort();
    noms
}

#[test]
fn le_releve_voit_les_textes_oublies() {
    let code = r##"
        // « commentaire » ignoré
        fn f<'a>(x: &'a str) {
            montrer("Exporter la liste");
            montrer(tr("Déjà traduit"));
            montrer(tr(crate::os!("Sur ce PC", "Sur ce Mac")));
            montrer(&trf!("{n} titres", n = lire("tracks")));
            montrer(&format!("{} titres", 3));
            let c = ['"', '\'', '{'];
            montrer("Exporter");
        }
        #[cfg(test)]
        mod tests { fn g() { montrer("Texte de test") } }
        const FIN: &str = "À la fin";
    "##;
    let oublis: Vec<_> = textes("essai.rs", code)
        .into_iter()
        .filter(|(_, t, traduit)| !traduit && visible(t))
        .map(|(ligne, t, _)| (ligne, t))
        .collect();
    assert_eq!(
        oublis,
        [
            (4, "Exporter la liste".into()),
            (8, "{} titres".into()),
            (10, "Exporter".into()),
            (14, "À la fin".to_owned()),
        ]
    );
    for technique in [
        "track",
        "spotify:track:{id}",
        "--audio-device",
        "cache_mb",
        "DJ",
    ] {
        assert!(!visible(technique), "{technique}");
    }
}

#[test]
fn langue_du_systeme_et_reglage() {
    for (code, langue) in [
        (Some("fr-FR"), Francais),
        (Some("fr_CA"), Francais),
        (Some("FR"), Francais),
        (Some("en-US"), Anglais),
        (Some("de-DE"), Anglais),
        (Some("fry-NL"), Anglais),
        (None, Anglais),
    ] {
        assert_eq!(Langue::du_systeme(code), langue, "{code:?}");
    }
    // Le système répond, quelle que soit la machine de test.
    assert!(crate::platform::langue::systeme().is_none_or(|s| s.len() >= 2));
    for c in [None, Some(Francais), Some(Anglais)] {
        assert_eq!(choix(Some(code(c))), c);
        assert_eq!(voisin(voisin(c, 1), -1), c);
        assert_eq!(voisin(voisin(voisin(c, 1), 1), 1), c);
    }
    assert_eq!(choix(Some("xx")), None);
    assert_eq!(choix(None), None);
    // `actuelle` retrouve la langue par son rang.
    for (i, l) in Langue::TOUTES.into_iter().enumerate() {
        assert_eq!(l as usize, i);
    }
}

#[test]
fn formats_francais_et_anglais() {
    choisir(Some(Francais));
    assert_eq!(titres(0), "0 titre");
    assert_eq!(titres(1), "1 titre");
    assert_eq!(titres(2), "2 titres");
    assert_eq!(contenu("12 titres"), "12 titres");
    assert_eq!(tr("genre|Titre"), "Titre");
    assert_eq!(crate::ui::megabytes(173_000_000), "173 Mo");
    choisir(Some(Anglais));
    assert_eq!(titres(0), "0 songs");
    assert_eq!(titres(1), "1 song");
    assert_eq!(contenu("12 titres"), "12 songs");
    assert_eq!(contenu("1 titre"), "1 song");
    assert_eq!(contenu("Les titres"), "Les titres");
    assert_eq!(contenu(""), "");
    assert_eq!(crate::ui::megabytes(173_000_000), "173 MB");
    assert_eq!(crate::dates::added("2020-12-28"), "Dec 28, 2020");
    // Une valeur venue de Spotify n'est ni traduite ni relue.
    assert_eq!(trf!("Par {nom}", nom = "{n} Titres"), "By {n} Titres");
}

#[test]
fn les_messages_se_reconnaissent_dans_toutes_les_langues() {
    use crate::account::{AUTH, HTTP};
    choisir(Some(Anglais));
    let message = tr(AUTH);
    assert_ne!(message, AUTH);
    choisir(Some(Francais));
    assert!(est(message, AUTH) && est(AUTH, AUTH));
    assert_eq!(relire(message), Some(AUTH));
    assert_eq!(relire("Titre inconnu d'un artiste"), None);
    assert!(est_rempli(
        "Spotify returned error 400.",
        HTTP,
        &[("code", &400)]
    ));
}

#[test]
fn la_langue_change_aussitot_et_reste_enregistree() {
    use crate::{app::App, preferences::Setting};
    let mut a = App::new(false);
    a.tell(tr("Minuteur annulé."));
    a.connect.error = tr(crate::connect::GRANT).into();
    a.apply_option(Setting::Language(-1));
    assert_eq!(a.options.language, Some(Anglais));
    assert_eq!(actuelle(), Anglais);
    assert_eq!(a.notice, "Timer canceled.");
    assert!(a.connect.needs_login());
    let v = a.layout_value();
    assert_eq!(v["language"], "en");
    let mut b = crate::preferences::Options::default();
    b.restore(&v);
    assert_eq!(b.language, Some(Anglais));
    // Rétablir l'affichage garde la langue.
    a.apply_option(Setting::Reset);
    assert_eq!(a.options.language, Some(Anglais));
    a.apply_option(Setting::Language(1));
    assert_eq!(a.options.language, None);
    assert_eq!(a.layout_value()["language"], "auto");
}
