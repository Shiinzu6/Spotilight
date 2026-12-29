//! Inventaire des sorties audio du Mac. Soloist attend l'UID CoreAudio.
use super::tap::hal;
use crate::audio::Output;
use crate::langue::tr;

pub fn outputs() -> Vec<Output> {
    let mut list = vec![Output {
        id: String::new(),
        name: tr("Par défaut").into(),
    }];
    // Inventaire en lecture seule. Aucun flux ouvert, aucun réglage modifié.
    list.extend(
        hal::devices()
            .into_iter()
            .filter(|&d| hal::has_output(d) && !hal::hidden(d))
            .filter_map(|d| {
                Some(Output {
                    id: hal::text(d, hal::UID)?,
                    name: hal::text(d, hal::NAME)?,
                })
            }),
    );
    list[1..].sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    list
}
#[test]
fn inventory_starts_with_the_default_output() {
    let list = outputs();
    println!("{list:?}");
    assert!(list[0].id.is_empty());
    assert!(list[1..]
        .iter()
        .all(|o| !o.id.is_empty() && !o.name.is_empty()));
}
