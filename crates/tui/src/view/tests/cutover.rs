//! In production or in development: the palette marks the project of the conversation shown in
//! development (all of it a hard cutover, said in the dock), or its feature not yet in
//! production, which counts only in a project in production.

use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::Action;
use crate::app::tests::app;

#[test]
fn the_project_and_the_feature_say_what_is_in_production() {
    in_lang(Lang::En, || {
        let mut a = app();
        let mut list = a.list.clone();
        list[0].folders = vec!["C:/work/site".into()];
        a.list = list;
        let offered = |a: &crate::app::App<_>| a.actions();
        assert!(offered(&a).contains(&Action::ProjectDev));
        assert!(offered(&a).contains(&Action::Unreleased));

        a.run(Action::Unreleased);
        assert!(a.port.took("set_unreleased a true"));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 feature not yet in production", &lines);
        assert!(has(&lines, "Feature not yet in production: hardcutover"));
        assert!(offered(&a).contains(&Action::AsProject));

        a.run(Action::ProjectDev);
        assert_eq!(a.port.count("project C:/work/site"), 1);
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 project in development", &lines);
        assert!(has(
            &lines,
            "Project in development: changes by hardcutover"
        ));
        let now = offered(&a);
        assert!(now.contains(&Action::ProjectProd));
        assert!(
            !now.contains(&Action::AsProject),
            "all of it, whatever the feature"
        );
    });
}
