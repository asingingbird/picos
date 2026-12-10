<script lang="ts">
  import { RefreshCw } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';

  interface Props {
    /** The user's answer: whether picos may check for updates. */
    onanswer: (enabled: boolean) => void;
  }

  let { onanswer }: Props = $props();
</script>

<!-- Non-modal: the app stays usable, and the question waits for an answer. -->
<section class="prompt" aria-labelledby="update-prompt-title" aria-describedby="update-prompt-body">
  <span class="icon"><RefreshCw size={16} strokeWidth={1.5} /></span>
  <div class="text">
    <h2 id="update-prompt-title">{t('update.prompt.title')}</h2>
    <p id="update-prompt-body">{t('update.prompt.body')}</p>
  </div>
  <div class="buttons">
    <Button onclick={() => onanswer(false)}>{t('update.prompt.no')}</Button>
    <Button variant="primary" onclick={() => onanswer(true)}>{t('update.prompt.yes')}</Button>
  </div>
</section>

<style>
  /* Beside the info or edit panel (`--side-panel`, set by App.svelte) when
     the window has room for both, over it otherwise. */
  .prompt {
    --prompt-width: min(calc(340px * var(--ui-scale)), 100vw - 2 * var(--space-3));
    position: fixed;
    top: calc(var(--titlebar-height) + var(--space-3));
    right: calc(
      var(--space-3) + min(var(--side-panel, 0px), 100vw - var(--prompt-width) - 2 * var(--space-3))
    );
    z-index: 40;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-3);
    width: var(--prompt-width);
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    animation: prompt-in var(--duration-slow) var(--ease);
  }

  .icon {
    display: grid;
    place-items: center;
    width: var(--control-height);
    height: var(--control-height);
    border-radius: 50%;
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    color: var(--accent-text);
  }

  .icon :global(svg) {
    width: var(--icon-size);
    height: var(--icon-size);
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  h2 {
    margin: 0;
    font: var(--text-headline);
  }

  p {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  /* Under the icon and the text, so both buttons fit on one line. */
  .buttons {
    display: flex;
    flex-wrap: wrap;
    grid-column: 1 / -1;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  @keyframes prompt-in {
    from {
      opacity: 0;
      translate: calc(var(--space-3) * var(--motion)) 0;
    }
  }
</style>
