//! The compact File > New form shares its preset catalog and settings with the card browser.

use super::cards::{self, Left, TabId};
use super::{BitDepth, CardSource, ColorMode, DocumentOptions, DocumentSettings, NewDocumentWords, Read, Session, details};
use crate::buttons::Button;
use crate::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, Sizing, clicked};
use crate::display::Text;
use crate::form::Field;
use crate::pickers::Select;
use crate::runtime::env::Units;
use egui::Ui;

#[derive(Clone, Copy)]
pub(super) enum PresetAction {
    Save,
    Delete,
}

pub(super) fn preset_selector<S: DocumentSettings>(ui: &mut Ui, session: &mut Session<S>, values: &mut S, read: &Read<'_, S>) {
    let words = read.words;
    let cx = cards::card_cx(session, values, read);
    let mut entries = vec![Entry::new(None, words.custom.clone())];
    let mut choices = Vec::new();
    if let Some((index, card)) = S::recent_cards(&cx).into_iter().enumerate().find(|(_, card)| card.source == CardSource::Clipboard) {
        let key = (TabId::Recent, index);
        entries.push(Entry::new(Some(key), card.title.clone()));
        choices.push((key, card));
    }
    for tab in (0..read.categories.len()).map(TabId::Category).chain([TabId::Saved]) {
        let group = cards::cards_of(tab, read.library, read.recent_items, &cx);
        if tab == TabId::Saved && !group.is_empty() {
            entries.push(Entry::heading(words.saved.clone()));
        }
        for (index, card) in group.into_iter().enumerate() {
            entries.push(Entry::new(Some((tab, index)), card.title.clone()));
            choices.push(((tab, index), card));
        }
    }
    let current = session.card.map(|index| (session.tab, index));
    Field::new(words.presets.clone()).id_salt("presets").show(ui, |ui, _| {
        let selected = Select::new(words.presets.clone(), Bind::given(current), &entries).sizing(Sizing::FillWidth).show(ui);
        match selected.value() {
            Some(Some(key)) => {
                if let Some((_, card)) = choices.iter().find(|(id, _)| id == key) {
                    values.apply_card(card, read.setup, &mut session.memory);
                    session.tab = key.0;
                    session.card = Some(key.1);
                }
            }
            Some(None) => session.card = None,
            None => {}
        }
    });
}

pub(super) fn actions<S: DocumentSettings>(ui: &mut Ui, session: &mut Session<S>, words: &NewDocumentWords, units: &Units, bytes: u64) {
    let available = session.naming.is_none();
    let save = Button::new(words.save_preset_button.clone()).enabled(available).sizing(Sizing::FillWidth).show(ui);
    if clicked(&save) {
        session.preset_action = Some(PresetAction::Save);
    }
    let can_delete = available && session.tab == TabId::Saved && session.card.is_some();
    let delete = Button::new(words.delete_preset_button.clone()).enabled(can_delete).sizing(Sizing::FillWidth).show(ui);
    if clicked(&delete) {
        session.preset_action = Some(PresetAction::Delete);
    }
    // The action column measures to its contents. Use the viewport to shorten the gap on small screens.
    ui.add_space((ui.ctx().content_rect().height() - 260.0).clamp(0.0, 28.0));
    ui.vertical_centered(|ui| {
        Text::new(words.image_size.clone()).show(ui);
        Text::new(units.file_size(bytes)).show(ui);
    });
}

pub(super) fn apply_preset_action<S: DocumentSettings>(session: &mut Session<S>, read: &Read<'_, S>, left: &mut Left<S>) {
    match session.preset_action.take() {
        Some(PresetAction::Save) => {
            session.naming = Some(details::proposed_name(read));
            session.name_tried = false;
            session.focus_preset_name = true;
        }
        Some(PresetAction::Delete) if session.tab == TabId::Saved => {
            if let Some(item) = session.card.and_then(|index| read.library.items().into_iter().filter(|item| item.value.fits()).nth(index)) {
                left.delete.push(item.id);
            }
        }
        _ => {}
    }
}

pub(super) fn image_bytes(options: &DocumentOptions) -> u64 {
    let channels = match options.color_mode {
        ColorMode::Bitmap | ColorMode::Grayscale => 1,
        ColorMode::Rgb | ColorMode::Lab => 3,
        ColorMode::Cmyk => 4,
    };
    let bits = match options.depth {
        BitDepth::One => 1,
        BitDepth::Eight => 8,
        BitDepth::Sixteen => 16,
        BitDepth::ThirtyTwo => 32,
    };
    (u64::from(options.size.width) * channels * bits).div_ceil(8) * u64::from(options.size.height)
}
