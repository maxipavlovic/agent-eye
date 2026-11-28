import { useSignal } from '@preact/signals';
import { signInWith } from '../data/auth';

/**
 * The way in for a page that has no token and was not opened with a link: an installed app keeps its
 * storage apart from the browser, so it cannot be given the link. Paste what `eye board` printed (the
 * link, or just its code); it is traded as the link is, and the board reloads with the token.
 */
export function PasteLink({ done = () => location.reload() }: { done?: () => void }) {
  const text = useSignal('');
  const said = useSignal<string | null>(null);
  const busy = useSignal(false);
  async function open(e: Event) {
    e.preventDefault();
    if (busy.value) return;
    busy.value = true;
    const why = await signInWith(text.value);
    busy.value = false;
    if (why === null) done();
    else said.value = why;
  }
  return (
    <form class="paste" onSubmit={open}>
      <input
        type="text"
        aria-label="Paste the link from eye board"
        placeholder="Paste the link from `eye board`"
        autocomplete="off"
        spellcheck={false}
        value={text.value}
        onInput={(e) => { text.value = e.currentTarget.value; said.value = null; }}
      />
      <button class="btn sm" type="submit" disabled={busy.value || !text.value.trim()}>OPEN</button>
      {said.value && <p class="pastemsg" role="alert">{said.value}</p>}
    </form>
  );
}
