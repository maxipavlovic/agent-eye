import type { SettingsInput, Source } from '../api/types';
import { failure, type Notify, type State } from './state';

/** The config keys the board may change, and the desktop notice for due reminders. */
export function settingsActions(src: Source, state: State, toast: Notify) {
  const { notice } = state;
  const fail = failure(toast);

  async function settings() {
    try {
      return await src.settings();
    } catch {
      return null;
    }
  }

  async function saveSettings(input: SettingsInput) {
    try {
      return await src.saveSettings(input);
    } catch (e) {
      return fail(e);
    }
  }

  function loadNotice() {
    src.remindSettings().then((s) => { notice.value = s; }, () => { notice.value = null; });
  }

  async function setNotice(on: boolean) {
    try {
      notice.value = await src.setRemindSettings({ notify: on });
    } catch (e) {
      fail(e);
    }
  }

  return { settings, saveSettings, loadNotice, setNotice };
}
