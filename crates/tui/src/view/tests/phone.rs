//! "Connect a phone": the code in blocks where the terminal holds it whole, the size it needs
//! where it does not, the card of a phone waiting.

use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use alpaa_engine::phone::{AskingPhone, PairingView};

use super::{draw, has, in_lang, show};
use crate::app::tests::app;
use crate::port::Msg;

const CODE: &str = "http://192.168.100.200:39999/#v=1&s=nKVdt3X8oVGkBEKChRCzkw\
                    &k=hSDwCYkwp1R0i33ctD73Wg2_Og0mOBr066Spjqqbtmo&t=AQIDBAUGBwgJCgsMDQ4PEA\
                    &l=192.168.100.200:39999&o=1";

#[test]
fn the_code_shows_whole_or_says_the_size_it_needs_and_a_phone_asks_in_its_place() {
    for (l, scan, small, asks) in [
        (
            Lang::En,
            "Scan this code",
            "Make the terminal larger",
            "A phone wants to connect",
        ),
        (
            Lang::Fr,
            "Scanne ce code",
            "Agrandis le terminal",
            "Un téléphone veut se connecter",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.open_phone();
            let code = PairingView {
                code: Some(CODE.into()),
                ..PairingView::default()
            };
            a.handle(Msg::Engine(Box::new(EngineEvent::Pairing(code))));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 phone code"), &lines);
            assert!(has(&lines, scan), "the sentence under the code");
            assert!(
                lines.iter().any(|r| r.contains('\u{2588}')),
                "the code, in blocks"
            );
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 phone too small"), &lines);
            assert!(has(&lines, small));
            assert!(
                !lines.iter().any(|r| r.contains('\u{2580}')),
                "never a code cut"
            );

            let asking = PairingView {
                asking: Some(AskingPhone {
                    key: "k".into(),
                    name: Some("Pixel 8".into()),
                }),
                ..PairingView::default()
            };
            a.handle(Msg::Engine(Box::new(EngineEvent::Pairing(asking))));
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 phone asking"), &lines);
            assert!(has(&lines, asks) && has(&lines, "Pixel 8"));
        });
    }
}
