//! What the interfaces say of rooms, in French and in English (AGENTS.md §9), the same in every
//! interface: the room's members and their state, the gestures of the palettes and menus, and
//! the notices that offer them back.

/// The texts of rooms, as functions in the interface's language, and the same table by name for
/// the phone's page.
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    /// The room's line above its composer: how many members, a click away.
    room_members_one { fr: "1 membre", en: "1 member" }
    room_members_many { fr: "{n} membres", en: "{n} members" }
    /// One of them disconnected, then `{off}` of them.
    room_members_off_one { fr: "{members}, 1 déconnecté", en: "{members}, 1 disconnected" }
    room_members_off { fr: "{members}, {off} déconnectés", en: "{members}, {off} disconnected" }
    /// The members line with their names: `{head}`, the line above, `{names}`, their `@name`.
    room_members_list { fr: "{head} : {names}", en: "{head}: {names}" }
    room_no_member {
        fr: "Aucun membre : mets une conversation dans ce salon depuis la palette",
        en: "No member: put a conversation in this room from the palette",
    }
    /// A room nobody wrote in yet, in the place of its thread.
    room_empty_title { fr: "Rien n'a encore été dit ici", en: "Nothing was said here yet" }
    room_empty_body {
        fr: "Écris au salon : @nom s'adresse à un membre, les autres le lisent en y passant.",
        en: "Write to the room: @name speaks to a member, the others read it when they come by.",
    }
    /// A member in the room's menu: its `@name`, and that it is disconnected.
    room_member_off { fr: "@{name} (déconnecté)", en: "@{name} (disconnected)" }
    room_connect { fr: "Reconnecter", en: "Connect" }
    room_disconnect { fr: "Déconnecter", en: "Disconnect" }
    room_remove { fr: "Retirer du salon", en: "Take out of the room" }
    room_open_member { fr: "Ouvrir", en: "Open" }
    /// The room's composer, empty.
    room_hint { fr: "Écrire dans le salon, @nom pour parler à un membre", en: "Write in the room, @name to speak to a member" }
    /// A room's name when the user makes one.
    room_name { fr: "Salon", en: "Room" }
    /// The window's button on a member: its room, opened beside it.
    room_beside { fr: "Salon de cette conversation", en: "This conversation's room" }
    /// The palettes.
    room_open_entry { fr: "Ouvrir le salon de cette conversation", en: "Open this conversation's room" }
    room_new_entry { fr: "Nouveau salon avec cette conversation", en: "New room with this conversation" }
    room_add_entry { fr: "Mettre dans le salon : {room}", en: "Put in the room: {room}" }
    room_leave_entry { fr: "Retirer cette conversation de son salon", en: "Take this conversation out of its room" }
    room_off_entry { fr: "Déconnecter cette conversation de son salon", en: "Disconnect this conversation from its room" }
    room_on_entry { fr: "Reconnecter cette conversation à son salon", en: "Connect this conversation to its room again" }
    room_merge_entry { fr: "Fusionner ce salon dans : {room}", en: "Merge this room into: {room}" }
    /// What a gesture did, offered back by the notice.
    room_added { fr: "« {title} » mise dans « {room} »", en: "“{title}” put in “{room}”" }
    room_removed { fr: "« {title} » retirée du salon", en: "“{title}” taken out of the room" }
    room_connected { fr: "« {title} » reconnectée au salon", en: "“{title}” connected to the room again" }
    room_disconnected { fr: "« {title} » déconnectée du salon", en: "“{title}” disconnected from the room" }
    room_merged { fr: "Salon fusionné dans « {room} »", en: "Room merged into “{room}”" }
    room_changed_many { fr: "{n} changements des salons", en: "{n} room changes" }
    /// No room for this conversation (no folder, taken out).
    room_none {
        fr: "Cette conversation n'est dans aucun salon : donne-lui un dossier, ou mets-la dans un salon depuis la palette",
        en: "This conversation is in no room: give it a folder, or put it in a room from the palette",
    }
}

/// The room's line above its composer: its members, how many are disconnected.
pub fn members_line(n: usize, off: usize) -> String {
    // Allocated: the line, once per drawing.
    let members = match n {
        0 => return room_no_member().to_string(),
        1 => room_members_one().to_string(),
        n => room_members_many().replace("{n}", &n.to_string()),
    };
    match off {
        0 => members,
        1 => room_members_off_one().replace("{members}", &members),
        off => room_members_off()
            .replace("{members}", &members)
            .replace("{off}", &off.to_string()),
    }
}
