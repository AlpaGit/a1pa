//! The texts of the phone (docs/MOBILE.md) in the window: the pairing screen and the phones'
//! settings, in French and in English (AGENTS.md §9). Kept apart from `texts` for the files'
//! length.

use alpaa_engine::lang::{self, Lang};

alpaa_engine::texts! {
    /// The foot's phone icon, while no phone is paired.
    phone_entry_title { fr: "Connecter ton téléphone", en: "Connect your phone" }
    /// The foot's phone icon, once a phone is paired.
    phones_linked_one { fr: "1 téléphone connecté", en: "1 phone connected" }
    phones_linked_many { fr: "{n} téléphones connectés", en: "{n} phones connected" }
    /// The page opened from that icon: the paired phones, then another to connect.
    phones_list_head { fr: "Les téléphones connectés à ce PC.", en: "The phones connected to this PC." }
    /// A foot row's menu, and what the notice says after.
    entry_hide { fr: "Masquer", en: "Hide" }
    entry_hidden_phone_icon { fr: "Icône du téléphone masquée", en: "Phone icon hidden" }
    entries_hidden_many { fr: "{n} lignes masquées", en: "{n} rows hidden" }
    /// The palette, while a foot row is hidden.
    /// The palette, while the phone's row or icon shows.
    entry_hide_phone { fr: "Masquer « Connecter ton téléphone » du bas de la liste", en: "Hide \"Connect your phone\" at the foot of the list" }
    entries_show { fr: "Remontrer les lignes masquées du bas de la liste", en: "Show the hidden rows at the foot of the list" }
    phone_done { fr: "Terminé", en: "Done" }
    phone_another { fr: "Connecter un autre téléphone", en: "Connect another phone" }
    /// Under the code, the relay off: where the phone must be.
    phone_same_network {
        fr: "Le téléphone doit être sur le même réseau que ce PC. Le relais chiffré lui permet de joindre ce PC de partout.",
        en: "The phone must be on the same network as this PC. The encrypted relay lets it reach this PC from anywhere.",
    }
    /// Under that line: the relay on in one click (the settings keep its address and its switch).
    phone_relay_turn_on { fr: "Activer le relais", en: "Turn on the relay" }
    /// The relay on, while the app is served by the PC alone (docs/MOBILE.md §2.1): away from
    /// this network, the page already open on the phone keeps its link through the relay.
    phone_anywhere {
        fr: "Le relais est activé : hors de ce réseau, la page déjà ouverte sur le téléphone garde son lien par le relais.",
        en: "The relay is on: away from this network, the page already open on the phone keeps its link through the relay.",
    }
    /// The code opens the app on the relay's host (docs/MOBILE.md §2.1).
    phone_relay_app {
        fr: "Le téléphone ouvre l'app par le relais, de partout, et peut l'ajouter à son écran d'accueil.",
        en: "The phone opens the app through the relay, from anywhere, and can add it to its home screen.",
    }
    /// After a while with the code shown and no phone having loaded the page.
    phone_no_page {
        fr: "Le téléphone n'ouvre pas la page ? Vérifie qu'il est sur le même réseau, et que le pare-feu du PC laisse passer a1pa sur ce réseau.",
        en: "The phone does not open the page? Check that it is on the same network, and that the PC's firewall lets a1pa through on this network.",
    }
    /// This window does not host the engine (its data folder can't be held): no phone can join.
    phone_unavailable {
        fr: "Ce PC ne peut pas accueillir de téléphone pour l'instant : a1pa n'a pas pu prendre son dossier de données.",
        en: "This PC can't take a phone for now: a1pa could not hold its data folder.",
    }
    phones_title { fr: "Téléphone", en: "Phone" }
    phones_empty {
        fr: "Continue tes conversations depuis ton téléphone, sans compte : un QR code à scanner, une seule fois.",
        en: "Continue your conversations from your phone, with no account: one QR code to scan, once.",
    }
    phone_row { fr: "Téléphone appairé le {date} à {time}", en: "Phone paired on {date} at {time}" }
    phone_online { fr: "Connecté", en: "Connected" }
    phone_remove { fr: "Retirer", en: "Remove" }
    phone_removed { fr: "Téléphone retiré", en: "Phone removed" }
    phones_removed_many { fr: "{n} téléphones retirés", en: "{n} phones removed" }
    relay_title { fr: "Relais chiffré de bout en bout", en: "End-to-end encrypted relay" }
    relay_body {
        fr: "Joindre ce PC hors de son réseau, sans VPN ni port ouvert. Le relais transporte des messages chiffrés qu'il ne peut pas lire.",
        en: "Reach this PC away from its network, with no VPN or open port. The relay carries encrypted messages it cannot read.",
    }
    relay_online { fr: "Connecté au relais.", en: "Connected to the relay." }
    relay_connecting { fr: "Connexion au relais…", en: "Connecting to the relay…" }
    /// The relay's host does not serve this version's web app (docs/MOBILE.md §2.1).
    relay_no_app {
        fr: "Connecté au relais, qui n'a pas l'app de cette version : le QR code ouvre l'adresse locale.",
        en: "Connected to the relay, which doesn't have this version's app: the QR code opens the local address.",
    }
    relay_retrying {
        fr: "Relais injoignable pour l'instant : nouvel essai automatique.",
        en: "The relay is out of reach for now: trying again on its own.",
    }
    relay_bad_address {
        fr: "Cette adresse n'est pas celle d'un relais (wss://hôte).",
        en: "This is not a relay address (wss://host).",
    }
    relay_idle { fr: "Démarre dès qu'un téléphone est appairé.", en: "Starts once a phone is paired." }
    /// A route's box, ticked when it is on.
    route_enable { fr: "Activer", en: "Turn on" }
    lan_unavailable {
        fr: "L'adresse d'écoute n'est pas sur ce PC pour l'instant : nouvel essai automatique.",
        en: "The listening address is not on this PC for now: trying again on its own.",
    }
    lan_bad_address {
        fr: "L'adresse d'écoute des réglages n'en est pas une.",
        en: "The listening address in the settings is not one.",
    }
    lan_title { fr: "Réseau local", en: "Local network" }
    lan_open { fr: "Ouvert sur {at}.", en: "Open at {at}." }
    lan_auto {
        fr: "S'ouvre dès qu'un premier téléphone est appairé.",
        en: "Opens once a first phone is paired.",
    }
    lan_off { fr: "Fermé.", en: "Closed." }
    lan_starting { fr: "Ouverture…", en: "Opening…" }
    lan_busy {
        fr: "Le port est occupé pour l'instant : nouvel essai automatique.",
        en: "The port is busy for now: trying again on its own.",
    }
    /// A window that starts while the a1pa already running does not answer yet.
    joining_running { fr: "Connexion à l'a1pa déjà ouvert…", en: "Connecting to the a1pa already running…" }
}

/// "8 nov. 2026" in French, "Nov 8, 2026" in English, in the system's time zone.
pub fn short_date(secs: u32) -> String {
    short_date_in(lang::current(), secs)
}

/// The months as a short date names them, in each language.
const FR_MONTHS: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];
const EN_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn short_date_in(l: Lang, secs: u32) -> String {
    use chrono::{Datelike, TimeZone};
    let Some(at) = chrono::Local.timestamp_opt(i64::from(secs), 0).single() else {
        return String::new();
    };
    let month = at.month0() as usize;
    // The date as text, once per row shown.
    match l {
        Lang::Fr => format!("{} {} {}", at.day(), FR_MONTHS[month], at.year()),
        Lang::En => format!("{} {}, {}", EN_MONTHS[month], at.day(), at.year()),
    }
}

/// When a message of the thread was logged (`ms`, milliseconds since the epoch), as a message
/// shows it, in the system's time zone: "14:32" on the day of `now`, "Hier 14:32" the day
/// before, "12 déc. 14:32" earlier that year, "12 déc. 2025 14:32" before. None for a message
/// with no date.
pub fn message_time(ms: i64, now: chrono::DateTime<chrono::Local>) -> Option<String> {
    use chrono::{Datelike, TimeZone};
    if ms <= 0 {
        return None;
    }
    let at = chrono::Local.timestamp_millis_opt(ms).single()?;
    let (day, today) = (at.date_naive(), now.date_naive());
    let time = at.format("%H:%M");
    let month = at.month0() as usize;
    let this_year = day.year() == today.year();
    // The few characters drawn, once per row laid out.
    Some(match lang::current() {
        _ if day == today => time.to_string(),
        _ if today.pred_opt() == Some(day) => format!("{} {time}", super::yesterday_group()),
        Lang::Fr if this_year => format!("{} {} {time}", at.day(), FR_MONTHS[month]),
        Lang::En if this_year => format!("{} {}, {time}", EN_MONTHS[month], at.day()),
        Lang::Fr => format!("{} {} {} {time}", at.day(), FR_MONTHS[month], at.year()),
        Lang::En => format!("{} {}, {}, {time}", EN_MONTHS[month], at.day(), at.year()),
    })
}

/// "Phone paired on 8 nov. 2026 at 14:32": the minute tells two phones of one day apart.
pub fn phone_paired_on(secs: u32) -> String {
    use chrono::TimeZone;
    // The time as text, once per row shown.
    let time = chrono::Local
        .timestamp_opt(i64::from(secs), 0)
        .single()
        .map(|at| at.format("%H:%M").to_string())
        .unwrap_or_default();
    phone_row()
        .replace("{date}", &short_date(secs))
        .replace("{time}", &time)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message says its time alone the same day, "yesterday" the day before, its day and
    /// month that year, its year before; a message with no date says nothing.
    #[test]
    fn a_message_time_reads_by_how_long_ago() {
        use chrono::TimeZone;
        let at = |y, mo, d, h, mi| {
            chrono::Local
                .with_ymd_and_hms(y, mo, d, h, mi, 0)
                .earliest()
                .expect("a time")
        };
        let now = at(2026, 12, 17, 9, 5);
        let ms = |t: chrono::DateTime<chrono::Local>| t.timestamp_millis();
        // This thread's language only: the tests beside it keep the process's.
        let was = lang::tests_here(Some(Lang::Fr));
        assert_eq!(
            message_time(ms(at(2026, 12, 17, 0, 7)), now).as_deref(),
            Some("00:07")
        );
        assert_eq!(
            message_time(ms(at(2026, 12, 16, 23, 59)), now).as_deref(),
            Some("Hier 23:59")
        );
        assert_eq!(
            message_time(ms(at(2026, 3, 2, 14, 32)), now).as_deref(),
            Some("2 mars 14:32")
        );
        assert_eq!(
            message_time(ms(at(2025, 12, 31, 8, 0)), now).as_deref(),
            Some("31 déc. 2025 08:00")
        );
        assert_eq!(message_time(0, now), None);
        lang::tests_here(Some(Lang::En));
        assert_eq!(
            message_time(ms(at(2026, 3, 2, 14, 32)), now).as_deref(),
            Some("Mar 2, 14:32")
        );
        assert_eq!(
            message_time(ms(at(2026, 12, 16, 7, 1)), now).as_deref(),
            Some("Yesterday 07:01")
        );
        lang::tests_here(was);
    }

    #[test]
    fn a_date_reads_in_each_language() {
        // Midday UTC: the same day in every time zone the test may run in.
        let secs = 1_762_603_200;
        assert_eq!(short_date_in(Lang::Fr, secs), "8 nov. 2025");
        assert_eq!(short_date_in(Lang::En, secs), "Nov 8, 2025");
    }
}
