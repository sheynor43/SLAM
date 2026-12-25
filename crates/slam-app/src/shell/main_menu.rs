//! Routes main menu actions to the shell.

use slam_ui::menu::{MenuAction, MenuLink};

use super::{AppScreen, Nav, Navigated, ShellState};

impl ShellState {
    pub(super) fn act_on_main_menu(&mut self, action: MenuAction, now_ns: u64) -> Navigated {
        match action {
            MenuAction::Play => {
                self.ui_play_pressed = true;
                // It opens on what the menu plays, which plays on, as in lazer.
                if let Some(playing) = self.menu_track {
                    self.song_select.select(playing);
                }
                self.navigate_screens(Nav::Push(AppScreen::SongSelect), now_ns)
            }
            MenuAction::Settings => {
                self.open_settings(now_ns);
                Navigated::Stay
            }
            MenuAction::Skins => {
                self.open_skin_builder(now_ns);
                Navigated::Stay
            }
            MenuAction::Exit => Navigated::Exit,
            MenuAction::Link(link) => {
                self.feedback_request = Some(match link {
                    MenuLink::Site => crate::feedback::Kind::Website,
                    MenuLink::Github => crate::feedback::Kind::Github,
                    MenuLink::Support => crate::feedback::Kind::Support,
                });
                Navigated::Stay
            }
        }
    }
}
