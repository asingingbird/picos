<script lang="ts">
  import Button from '../../lib/design/Button.svelte';
  import ColorWell from '../../lib/design/ColorWell.svelte';
  import NumberField from '../../lib/design/NumberField.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Select from '../../lib/design/Select.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, errorKind, type QrContent, type QrLogo, type QrOptions, type QrPreview } from '../../lib/ipc/api';
  import { defaultSavePath, rememberSavePath } from '../../lib/last-dirs';
  import { fileName } from '../edit/export';
  import { blank, CREATABLE, optional, type QrKind } from './qr';

  interface Props {
    open: boolean;
    /** The image showing, which can go in the middle of the code. */
    imageId: number | null;
    onexported: (path: string) => void;
  }

  let { open = $bindable(), imageId, onexported }: Props = $props();

  /** What the last export did, told in the footer: the sheet covers the window's toasts. */
  let status = $state<{ text: string; failed: boolean } | null>(null);

  const uid = $props.id();
  let content = $state<QrContent>(blank('url'));
  let ecc = $state<QrOptions['ecc']>('M');
  let dark = $state('#000000');
  let light = $state('#ffffff');
  let transparent = $state(false);
  let quietZone = $state(4);
  let moduleSize = $state(8);
  let withLogo = $state(false);
  let logoArea = $state(0.12);
  let preview = $state<QrPreview | null>(null);
  let busy = $state(false);

  const options = $derived<QrOptions>({
    // A logo needs the most error correction; Rust raises it anyway.
    ecc: withLogo ? 'H' : ecc,
    dark,
    light: transparent ? 'transparent' : light,
    quietZone: Math.max(0, Math.round(Number.isFinite(quietZone) ? quietZone : 4)),
    module: Math.max(1, Math.round(Number.isFinite(moduleSize) ? moduleSize : 8)),
  });
  const logo = $derived<QrLogo | null>(withLogo && imageId !== null ? { image: imageId, area: logoArea } : null);

  // A newer preview request makes an older answer moot.
  let asked = 0;
  $effect(() => {
    const request = ++asked;
    const wanted = $state.snapshot(content) as QrContent;
    const settings = $state.snapshot(options) as QrOptions;
    const center = logo ? { ...logo } : null;
    api.qrPreview(wanted, settings, center).then(
      (next) => {
        if (request === asked) preview = next;
      },
      () => {
        if (request === asked) preview = null;
      },
    );
  });

  const kinds = $derived(CREATABLE.map((value) => ({ value, label: t(`qr.kind.${value}`) })));
  const levels = (['L', 'M', 'Q', 'H'] as const).map((value) => ({ value, label: value }));
  const securities = $derived(
    (['wpa', 'wep', 'open'] as const).map((value) => ({ value, label: t(`qr.security.${value}`) })),
  );

  const styleChanged = $derived(
    ecc !== 'M' ||
      dark !== '#000000' ||
      light !== '#ffffff' ||
      transparent ||
      quietZone !== 4 ||
      moduleSize !== 8 ||
      withLogo ||
      logoArea !== 0.12,
  );

  function resetStyle(): void {
    ecc = 'M';
    dark = '#000000';
    light = '#ffffff';
    transparent = false;
    quietZone = 4;
    moduleSize = 8;
    withLogo = false;
    logoArea = 0.12;
  }

  async function exportAs(extension: 'png' | 'svg'): Promise<void> {
    const path = await api.dialogSaveFile({
      defaultPath: defaultSavePath(`${t('qr.fileName')}.${extension}`),
      filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
    });
    if (!path) return;
    rememberSavePath(path);
    busy = true;
    try {
      await api.qrExport($state.snapshot(content) as QrContent, $state.snapshot(options) as QrOptions, logo, path);
      status = { text: t('toast.exported', { name: fileName(path) }), failed: false };
      onexported(path);
    } catch (error) {
      status = { text: t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'toast.qrFailed'), failed: true };
    } finally {
      busy = false;
    }
  }
</script>

{#snippet field(label: string, value: string, change: (value: string) => void, type = 'text')}
  <label class="field">
    <span>{label}</span>
    <input class="text" {type} {value} oninput={(event) => change(event.currentTarget.value)} spellcheck="false" />
  </label>
{/snippet}

<!-- The QR generator (DESIGN.md §6.6): a code for a link, text, network, contact, email, or number. -->
<Sheet bind:open title={t('qr.createTitle')} closeLabel={t('qr.close')} width="calc(680px * var(--ui-scale))">
  <div class="layout">
    <div class="form">
      <section class="picos-card">
        <div class="row">
          <span id="{uid}-kind" class="row-label">{t('qr.type')}</span>
          <div class="select-wrap">
            <Select
              value={content.kind}
              options={kinds}
              onValueChange={(value) => (content = blank(value as QrKind))}
              labelledby="{uid}-kind"
            />
          </div>
        </div>
        <p class="hint">{t(`qr.kindDesc.${content.kind}`)}</p>

        {#if content.kind === 'text'}
          {@const current = content}
          <label class="field">
            <span>{t('qr.kind.text')}</span>
            <textarea class="text" rows="3" value={current.text} oninput={(event) => (content = { ...current, text: event.currentTarget.value })}></textarea>
          </label>
        {:else if content.kind === 'url'}
          {@const current = content}
          {@render field(t('qr.field.url'), current.url, (url) => (content = { ...current, url }), 'url')}
        {:else if content.kind === 'wifi'}
          {@const current = content}
          {@render field(t('qr.field.ssid'), current.ssid, (ssid) => (content = { ...current, ssid }))}
          <div class="row">
            <span id="{uid}-security" class="row-label">{t('qr.field.security')}</span>
            <SegmentedControl
              value={current.security}
              options={securities}
              onValueChange={(value) => (content = { ...current, security: value as typeof current.security })}
              labelledby="{uid}-security"
            />
          </div>
          {#if current.security !== 'open'}
            {@render field(t('qr.field.password'), current.password, (password) => (content = { ...current, password }))}
          {/if}
          <div class="row">
            <span id="{uid}-hidden" class="row-label">{t('qr.hidden')}</span>
            <Switch checked={current.hidden} onCheckedChange={(hidden) => (content = { ...current, hidden })} labelledby="{uid}-hidden" />
          </div>
        {:else if content.kind === 'vcard'}
          {@const current = content}
          {@render field(t('qr.field.name'), current.name, (name) => (content = { ...current, name }))}
          {@render field(t('qr.field.phone'), current.phone ?? '', (phone) => (content = { ...current, phone: optional(phone) }), 'tel')}
          {@render field(t('qr.field.email'), current.email ?? '', (email) => (content = { ...current, email: optional(email) }), 'email')}
          {@render field(t('qr.field.organization'), current.organization ?? '', (organization) => (content = { ...current, organization: optional(organization) }))}
          {@render field(t('qr.field.url'), current.url ?? '', (url) => (content = { ...current, url: optional(url) }), 'url')}
        {:else if content.kind === 'email'}
          {@const current = content}
          {@render field(t('qr.field.email'), current.address, (address) => (content = { ...current, address }), 'email')}
          {@render field(t('qr.field.subject'), current.subject ?? '', (subject) => (content = { ...current, subject: optional(subject) }))}
          {@render field(t('qr.field.body'), current.body ?? '', (body) => (content = { ...current, body: optional(body) }))}
        {:else}
          {@const current = content}
          {@render field(t('qr.field.phone'), current.number, (number) => (content = { ...current, number }), 'tel')}
        {/if}
      </section>

      <section class="picos-card">
        <div class="sec-hd">
          <h3 class="picos-section-title">{t('qr.style')}</h3>
          <Button variant="plain" size="sm" disabled={!styleChanged} onclick={resetStyle}>{t('qr.resetStyle')}</Button>
        </div>
        <div class="row">
          <span id="{uid}-ecc" class="row-label">{t('qr.ecc')}</span>
          <SegmentedControl value={options.ecc} options={levels} onValueChange={(value) => (ecc = value as QrOptions['ecc'])} labelledby="{uid}-ecc" />
        </div>
        <p class="hint">{t(`qr.eccDesc.${options.ecc}`)}</p>
        <div class="row">
          <span class="color">
            <span id="{uid}-dark" class="row-label">{t('qr.dark')}</span>
            <ColorWell value={dark} labelledby="{uid}-dark" oninput={(color) => (dark = color)} />
          </span>
          <span class="color">
            <span id="{uid}-light" class="row-label">{t('qr.light')}</span>
            <ColorWell value={light} labelledby="{uid}-light" disabled={transparent} oninput={(color) => (light = color)} />
          </span>
        </div>
        <div class="row">
          <span id="{uid}-transparent" class="row-label">{t('qr.transparent')}</span>
          <Switch checked={transparent} onCheckedChange={(value) => (transparent = value)} labelledby="{uid}-transparent" />
        </div>
        <div class="pair-grid">
          <label class="field">
            <span>{t('qr.quietZone')}</span>
            <NumberField value={quietZone} min={0} max={16} label={t('qr.quietZone')} onValueChange={(value) => (quietZone = value)} />
          </label>
          <label class="field">
            <span>{t('qr.module')}</span>
            <NumberField value={moduleSize} min={1} max={64} unit="px" label={t('qr.module')} onValueChange={(value) => (moduleSize = value)} />
          </label>
        </div>
        {#if imageId !== null}
          <div class="row">
            <span id="{uid}-logo" class="row-label">{t('qr.logo')}</span>
            <Switch checked={withLogo} onCheckedChange={(value) => (withLogo = value)} labelledby="{uid}-logo" />
          </div>
          {#if withLogo}
            <div class="row">
              <span id="{uid}-area" class="row-label">{t('qr.logoArea')}</span>
              <div class="area-slider">
                <Slider
                  value={logoArea * 100}
                  min={5}
                  max={20}
                  step={1}
                  onReset={() => (logoArea = 0.12)}
                  onValueChange={(percent) => (logoArea = percent / 100)}
                  labelledby="{uid}-area"
                  valuetext="{Math.round(logoArea * 100)}%"
                />
                <SliderValue
                  text="{Math.round(logoArea * 100)}%"
                  value={Math.round(logoArea * 100)}
                  min={5}
                  max={20}
                  label={t('qr.logoArea')}
                  onValueChange={(percent) => (logoArea = percent / 100)}
                />
              </div>
            </div>
          {/if}
        {/if}
      </section>
    </div>

    <div class="preview picos-card">
      {#if preview}
        <div class="code" class:transparent>
          <!-- Built by `picos_core::qr::encode_svg` from the fields above. -->
          {@html preview.svg}
        </div>
        <span class="picos-pill-badge tabular">{t('qr.size', { size: preview.width, modules: preview.modules })}</span>
        {#if preview.warn}<p class="note warning">{t('qr.logoWarning')}</p>{/if}
      {:else}
        <p class="note">{t('qr.empty')}</p>
      {/if}
    </div>
  </div>

  <footer>
    <span class="status" class:failed={status?.failed} role="status">{status?.text ?? ''}</span>
    <Button disabled={!preview || busy} onclick={() => void exportAs('svg')}>{t('qr.exportSvg')}</Button>
    <Button variant="primary" disabled={!preview || busy} onclick={() => void exportAs('png')}>{t('qr.exportPng')}</Button>
  </footer>
</Sheet>

<style>
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) calc(230px * var(--ui-scale));
    align-items: start;
    gap: var(--space-4);
    min-height: 0;
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  @container picos-sheet (max-width: 620px) {
    .layout {
      grid-template-columns: 1fr;
    }
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
  }

  .select-wrap {
    min-width: calc(160px * var(--ui-scale));
  }

  .sec-hd {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .hint {
    margin: calc(-4px * var(--ui-scale)) 0 0;
    color: var(--text-secondary);
    font: var(--text-caption);
    line-height: 1.4;
  }

  .row-label {
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .pair-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .area-slider {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .area-slider :global(.picos-slider) {
    --slider-width: 100%;
    flex: 1;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-height: var(--control-height);
    color: var(--text);
    font: var(--text-footnote);
  }

  .row > span {
    flex: none;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    color: var(--text);
    font: var(--text-footnote);
  }

  .text {
    box-sizing: border-box;
    width: 100%;
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--text);
    font: var(--text-body);
    resize: vertical;
  }

  .text:focus-visible {
    outline: 2px solid var(--accent-text);
    outline-offset: 2px;
  }

  .color {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .preview {
    position: sticky;
    top: 0;
    align-items: center;
  }

  .code {
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: 1;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--canvas);
  }

  .code :global(svg) {
    width: 88%;
    height: auto;
  }

  .code.transparent {
    background: repeating-conic-gradient(var(--checker-a) 0% 25%, var(--checker-b) 0% 50%) 50% / 12px 12px;
  }

  .note {
    margin: var(--space-2) 0 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
    text-align: center;
  }

  .warning {
    color: var(--warning-text);
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .status {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-secondary);
    font: var(--text-footnote);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status.failed {
    color: var(--danger-text);
  }
</style>
