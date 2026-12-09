import type { AdjustTool } from './adjust-tool.svelte';
import type { AnnotateTool } from './annotate-tool.svelte';
import type { CropTool } from './crop-tool.svelte';
import type { ResizeTool } from './resize-tool.svelte';
import type { WatermarkTool } from './watermark-tool.svelte';

/** A tool open in edit mode; it takes over the edit panel until Apply or Cancel. */
export type EditTool =
  | { kind: 'crop'; crop: CropTool }
  | { kind: 'resize'; resize: ResizeTool }
  | { kind: 'annotate'; annotate: AnnotateTool }
  | { kind: 'adjust'; adjust: AdjustTool }
  | { kind: 'watermark'; watermark: WatermarkTool };
