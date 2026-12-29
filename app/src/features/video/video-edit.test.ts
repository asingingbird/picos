import { describe, expect, it } from 'vitest';

import {
  formatTimecode,
  frameStepTime,
  snapKeyframeStart,
  stepSpeedRate,
  suggestedFramePath,
  suggestedVideoExportPath,
  VideoEditDocument,
} from './video-edit.svelte';

describe('video-edit helpers', () => {
  it('formats timecodes with centiseconds and optional hours', () => {
    expect(formatTimecode(0)).toBe('00:00.00');
    expect(formatTimecode(4.234)).toBe('00:04.23');
    expect(formatTimecode(65.5)).toBe('01:05.50');
    expect(formatTimecode(3661.09)).toBe('1:01:01.09');
    expect(formatTimecode(-5)).toBe('00:00.00');
  });

  it('snaps trim starts back to the nearest keyframe', () => {
    const kfs = [0, 2, 4, 6, 8];
    expect(snapKeyframeStart(kfs, 0)).toBe(0);
    expect(snapKeyframeStart(kfs, 3.9)).toBe(2);
    expect(snapKeyframeStart(kfs, 4.0)).toBe(4);
    expect(snapKeyframeStart(kfs, 9.5)).toBe(8);
  });

  it('steps speed rates cleanly across SPEED_STEPS', () => {
    expect(stepSpeedRate(1, 1)).toBe(1.25);
    expect(stepSpeedRate(1, -1)).toBe(0.75);
    expect(stepSpeedRate(4, 1)).toBe(4);
    expect(stepSpeedRate(0.25, -1)).toBe(0.25);
  });

  it('steps frames within video bounds', () => {
    expect(frameStepTime(1, 10, 25, 1)).toBeCloseTo(1.04, 5);
    expect(frameStepTime(1, 10, 25, -1)).toBeCloseTo(0.96, 5);
    expect(frameStepTime(0.01, 10, 25, -1)).toBe(0);
    expect(frameStepTime(9.99, 10, 25, 1)).toBe(10);
  });

  it('builds suggested export paths', () => {
    expect(
      suggestedVideoExportPath('/photos/clip.mov', 'mov', (stem) => `${stem}-edited`),
    ).toBe('/photos/clip-edited.mov');
    expect(
      suggestedVideoExportPath('/photos/clip.mp4', 'mp4', (stem) => `${stem}-edited`),
    ).toBe('/photos/clip-edited.mp4');
    expect(
      suggestedFramePath('/photos/clip.mp4', 4.5, 'png', (stem, time) => `${stem}-${time}`),
    ).toBe('/photos/clip-00-04-50.png');
    expect(
      suggestedFramePath('C:\\vid\\a.mp4', 1, 'jpeg', (stem, time) => `${stem}-${time}`),
    ).toBe('C:\\vid\\a-00-01-00.jpg');
  });
});

describe('VideoEditDocument', () => {
  it('supports trim clamping, orientation composition, mute, undo, redo, and reset', () => {
    const doc = new VideoEditDocument({
      duration: 10,
      keyframes: [0, 2, 4, 6, 8],
      hasAudio: true,
      editable: true,
    });
    expect(doc.changed).toBe(false);
    expect(doc.canUndo).toBe(false);
    expect(doc.toPlan()).toEqual({
      rotateQuarters: 0,
      mirrorHorizontal: false,
      muteAudio: false,
    });

    doc.setIn(5.2);
    expect(doc.trimStart).toBeCloseTo(5.2);
    expect(doc.snappedStart).toBe(4);
    expect(doc.hasTrim).toBe(true);

    doc.setOut(8.5);
    expect(doc.trimEnd).toBeCloseTo(8.5);
    expect(doc.trimmedDuration).toBeCloseTo(3.3);

    doc.turn(1);
    doc.flip('horizontal');
    doc.setMuteAudio(true);

    expect(doc.toPlan()).toEqual({
      trimStartSecs: doc.trimStart,
      trimEndSecs: doc.trimEnd,
      rotateQuarters: 1,
      mirrorHorizontal: true,
      muteAudio: true,
    });

    doc.undo();
    expect(doc.muteAudio).toBe(false);
    expect(doc.canRedo).toBe(true);
    doc.redo();
    expect(doc.muteAudio).toBe(true);

    doc.reset();
    expect(doc.changed).toBe(false);
    expect(doc.trimStart).toBe(0);
    expect(doc.trimEnd).toBe(10);
    expect(doc.orientation).toEqual({ turns: 0, mirrored: false });
    expect(doc.muteAudio).toBe(false);
  });

  it('ignores mute toggles when the video has no audio track', () => {
    const doc = new VideoEditDocument({
      duration: 5,
      keyframes: [0],
      hasAudio: false,
      editable: true,
    });
    doc.setMuteAudio(true);
    expect(doc.muteAudio).toBe(false);
    expect(doc.changed).toBe(false);
  });

  it('coalesces trim handle drags into a single undo step', () => {
    const doc = new VideoEditDocument({
      duration: 10,
      keyframes: [0, 4, 8],
      hasAudio: true,
      editable: true,
    });
    doc.beginTrimDrag();
    doc.previewIn(1);
    doc.previewIn(2);
    doc.previewIn(3.5);
    doc.commitTrimDrag();
    expect(doc.trimStart).toBeCloseTo(3.5);
    expect(doc.canUndo).toBe(true);
    doc.undo();
    expect(doc.trimStart).toBe(0);
    expect(doc.canUndo).toBe(false);
  });

  it('ignores all edit mutations when editable is false', () => {
    const doc = new VideoEditDocument({
      duration: 10,
      keyframes: [],
      hasAudio: true,
      editable: false,
    });
    doc.setIn(2);
    doc.setOut(6);
    doc.setTrim(1, 5);
    doc.turn(1);
    doc.flip('horizontal');
    doc.setMuteAudio(true);
    doc.beginTrimDrag();
    doc.previewIn(3);
    doc.commitTrimDrag();
    expect(doc.changed).toBe(false);
    expect(doc.canUndo).toBe(false);
    expect(doc.trimStart).toBe(0);
    expect(doc.trimEnd).toBe(10);
    expect(doc.orientation).toEqual({ turns: 0, mirrored: false });
    expect(doc.muteAudio).toBe(false);
  });
});
