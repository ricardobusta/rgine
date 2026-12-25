//! The frame loop for a system that the engine polls, such as a console.
use crate::{
    native_failure::{Choice, NativeGame, catch},
    platform::{AudioSink, Event, Platform},
};
use anyhow::{Context, Result};
use std::time::Duration;

/// Time between frames of the error window, which runs no ticks.
const WINDOW_FRAME: Duration = Duration::from_millis(16);

/// Play until the system or the user closes the game. Failures open the error
/// window. This returns an error when nothing can show one, and at the end of
/// a development run that had errors.
pub fn run<P: Platform>(platform: &mut P, game: &mut NativeGame) -> Result<()> {
    Player {
        platform,
        game,
        graphics: None,
        audio: None,
    }
    .run()
}

struct Player<'a, P: Platform> {
    platform: &'a mut P,
    game: &'a mut NativeGame,
    graphics: Option<P::Graphics>,
    audio: Option<P::Audio>,
}

impl<P: Platform> Player<'_, P> {
    fn run(&mut self) -> Result<()> {
        let graphics = catch(|| self.platform.graphics()).or_else(|error| self.stop(error))?;
        self.game.started(&graphics);
        self.graphics = Some(graphics);
        self.audio = match self.platform.audio() {
            Ok(audio) => Some(audio),
            Err(error) => {
                eprintln!("Audio output unavailable: {error:#}");
                None
            }
        };
        loop {
            while let Some(event) = self.platform.event() {
                if matches!(event, Event::Quit) {
                    return self.quit();
                }
                let choice = catch(|| self.handle(event));
                if self.settle(choice)? {
                    return self.quit();
                }
            }
            let window = self.game.failures.is_open();
            let choice = catch(|| self.frame());
            // The window itself could not be drawn.
            let choice = match choice {
                Err(error) if window => return self.stop(error),
                choice => choice,
            };
            if self.settle(choice)? {
                return self.quit();
            }
            self.platform.wait(if self.game.failures.is_open() {
                self.platform.now() + WINDOW_FRAME
            } else {
                self.game.host.next_tick()
            });
        }
    }

    fn handle(&mut self, event: Event) -> Result<Option<Choice>> {
        let NativeGame { host, failures, .. } = &mut *self.game;
        match event {
            Event::Suspend => {
                host.suspend(self.audio.as_mut())?;
                failures.set_running(false);
            }
            Event::Resume => {
                failures.set_running(true);
                host.resume();
            }
            Event::Quit => {}
            // The error window owns the input while it is open.
            Event::Key { code, down, .. } if failures.is_open() => {
                return Ok(down.then(|| failures.key(&code)).flatten());
            }
            Event::Pointer(pointer) if failures.is_open() => {
                return Ok(failures.contact(self.platform.display(), &pointer));
            }
            Event::Touch(touch) if failures.is_open() => {
                return Ok(failures.touch(self.platform.display(), touch));
            }
            Event::Key {
                code,
                text,
                down,
                repeat,
            } => host.key(&code, &text, down, repeat),
            Event::Pointer(pointer) => host.queue_pointer(pointer),
            Event::Touch(touch) => host.queue_touch(touch),
        }
        Ok(None)
    }

    fn frame(&mut self) -> Result<Option<Choice>> {
        let graphics = self.graphics.as_mut().context("missing renderer")?;
        let display = self.platform.display();
        let gamepads = self.platform.gamepads();
        if self.game.failures.is_open() {
            let choice = self.game.failures.gamepads(&gamepads);
            self.game.draw_window(graphics, display)?;
            return Ok(choice);
        }
        let host = &mut self.game.host;
        if host.session().is_some_and(|game| !game.frame.suspended) {
            host.controls.gamepads(gamepads);
        }
        if host.advance(self.platform.now(), display, self.audio.as_mut())? {
            self.game.present(graphics, display, self.audio.is_none())?;
        } else {
            self.game.present_loading(graphics, display)?;
        }
        Ok(None)
    }

    /// Carry out a choice from the error window, or open it for a failure.
    /// Returns whether to quit.
    fn settle(&mut self, choice: Result<Option<Choice>>) -> Result<bool> {
        let result = match choice {
            Ok(None) => Ok(()),
            Ok(Some(Choice::Quit)) => {
                self.game.failures.close();
                return Ok(true);
            }
            Ok(Some(Choice::Resume)) => {
                self.game.failures.close();
                Ok(())
            }
            Ok(Some(Choice::Copy)) => {
                let platform = &mut *self.platform;
                self.game.failures.copy(|text| platform.copy_text(text));
                Ok(())
            }
            Ok(Some(Choice::Restart)) => {
                if let Some(audio) = &mut self.audio {
                    let _ = audio.clear();
                }
                catch(|| self.game.restart())
            }
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            self.game.host.controls.clear();
            if let Err(error) = self.game.fail(error, &mut self.graphics) {
                return self.stop(error);
            }
        }
        Ok(false)
    }

    /// The game's last chance to save.
    fn quit(&mut self) -> Result<()> {
        if let Err(error) = catch(|| self.game.host.suspend(self.audio.as_mut())) {
            // The log keeps the reason why the last save is missing.
            let error = error.context("The game could not save on exit");
            self.game.failures.report(&error, None, false);
        }
        self.game.finish()
    }

    /// Nothing can draw the error window.
    fn stop<T>(&mut self, error: anyhow::Error) -> Result<T> {
        let platform = &mut *self.platform;
        self.game
            .show_system_dialog(&error, |title, text| platform.message(title, text));
        Err(error)
    }
}
