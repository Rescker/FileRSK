//! Ícones Phosphor (MIT), expostos por nome semântico.
//!
//! A crate `egui-phosphor` embute a fonte e, com a feature `subset`, recorta em tempo de
//! compilação apenas os glifos listados abaixo — o binário ganha alguns KB em vez dos ~490 KB
//! da fonte completa. Trocar de biblioteca é uma mudança deste arquivo.

egui_phosphor::subset! {
    pub mod icons {
        use regular::{
            ARROW_LEFT, ARROW_RIGHT, ARROWS_CLOCKWISE, CARET_DOWN, CARET_RIGHT,
            CLOCK_COUNTER_CLOCKWISE, EYE, EYE_SLASH, FILE, FILE_PLUS, FOLDER, FOLDER_OPEN,
            FOLDER_PLUS, GEAR, HARD_DRIVES, HOUSE, MOON, PAUSE, PLAY, SCROLL, SUN, TRASH, X,
        };
    }
}

pub use icons::regular::{
    ARROW_LEFT, ARROW_RIGHT, ARROWS_CLOCKWISE, CARET_DOWN, CARET_RIGHT, CLOCK_COUNTER_CLOCKWISE,
    EYE, EYE_SLASH, FILE, FILE_PLUS, FOLDER, FOLDER_OPEN, FOLDER_PLUS, GEAR, HARD_DRIVES, HOUSE,
    MOON, PAUSE, PLAY, SCROLL, SUN, TRASH, X,
};

/// Instala a fonte de ícones no contexto. Chamar uma única vez, no startup.
///
/// Usa a fonte crua do subset, **sem** `FontTweak`: o `y_offset_factor: 0.1` do helper
/// `add_to_fonts` empurra os glifos ~1,5 px para baixo e os desalinha do centro dos botões.
pub fn install(ctx: &eframe::egui::Context) {
    use eframe::egui::{FontData, FontDefinitions, FontFamily};
    use std::sync::Arc;

    let mut fonts = FontDefinitions::default();
    let data = FontData::from_static(&icons::regular::FONT);
    fonts
        .font_data
        .insert("filersk-icons".to_owned(), Arc::new(data));
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        // Depois da fonte de texto: só caracteres que ela não cobre (os ícones) caem aqui.
        let at = family.len().min(1);
        family.insert(at, "filersk-icons".to_owned());
    }
    ctx.set_fonts(fonts);
}
