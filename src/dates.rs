use crate::langue::{a_traduire, tr};
use std::time::{SystemTime, UNIX_EPOCH};

fn date_utc(iso: &str) -> Option<u64> {
    if !iso.ends_with('Z') || iso.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let read = |a, b| iso.get(a..b)?.parse::<u64>().ok();
    let (year, month, day) = (read(0, 4)?, read(5, 7)?, read(8, 10)?);
    let (h, m, s) = (read(11, 13)?, read(14, 16)?, read(17, 19)?);
    if year < 1970
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || h > 23
        || m > 59
        || s > 60
    {
        return None;
    }
    // Début d'année en mars pour garder le jour bissextile en fin de cycle.
    let y = year - u64::from(month <= 2);
    let month = (month + 9) % 12;
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * month + 2) / 5 + day - 1 - 719468;
    Some(days * 86400 + h * 3600 + m * 60 + s)
}
fn format_date(iso: &str, now: u64) -> String {
    if let Some(age) = date_utc(iso).and_then(|then| now.checked_sub(then)) {
        let (n, un, plusieurs) = match age {
            0..=59 => return tr("À l’instant").into(),
            60..=3599 => (
                age / 60,
                a_traduire("il y a {n} minute"),
                a_traduire("il y a {n} minutes"),
            ),
            3600..=86399 => (
                age / 3600,
                a_traduire("il y a {n} heure"),
                a_traduire("il y a {n} heures"),
            ),
            _ => (
                age / 86400,
                a_traduire("il y a {n} jour"),
                a_traduire("il y a {n} jours"),
            ),
        };
        if age < 7 * 86400 {
            return trf!(if n > 1 { plusieurs } else { un }, n = n);
        }
    }
    let Some(day) = iso.get(..10) else {
        return String::new();
    };
    if !day.is_ascii() {
        return String::new();
    }
    let month = day[5..7].parse::<usize>().unwrap_or_default();
    // Une seule clé : « mars » et « mai » s'écrivent pareil en entier.
    let names = tr("janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc.");
    let Some(name) = month.checked_sub(1).and_then(|i| names.split(' ').nth(i)) else {
        return String::new();
    };
    date(day[8..].trim_start_matches('0'), name, &day[..4])
}
pub fn date(day: impl std::fmt::Display, month: &str, year: &str) -> String {
    trf!("{jour} {mois} {an}", jour = day, mois = month, an = year)
}
pub fn added(iso: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_date(iso, now)
}
#[test]
fn relative_and_calendar_dates() {
    assert_eq!(date_utc("1970-01-01T00:00:00Z"), Some(0));
    let now = date_utc("2024-03-01T01:00:00Z").unwrap();
    assert_eq!(format_date("2024-02-29T18:00:00Z", now), "il y a 7 heures");
    assert_eq!(format_date("2024-02-29T01:00:00Z", now), "il y a 1 jour");
    assert_eq!(format_date("2023-08-03", now), "3 août 2023");
}
