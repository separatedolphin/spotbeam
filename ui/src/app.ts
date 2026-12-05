import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from '@modelcontextprotocol/ext-apps';

interface PointCoords {
  x: number;
  y: number;
}

interface BoxRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface CaptureItem {
  id: string;
  mode: string;
  source: string;
  width: number;
  height: number;
  created_iso: string;
  age_seconds: number;
  note: string;
  pending: boolean;
  has_context_image: boolean;
  context_width?: number;
  context_height?: number;
  point?: PointCoords;
  selected_box?: BoxRect;
  resource_uri: string;
  context_resource_uri?: string;
  thumbnail_data_url?: string;
}

interface ContextStatePayload {
  unchanged?: boolean;
  revision: string;
  pending_count: number;
  auto_attach_ttl_seconds: number;
  hotkeys: {
    quick_capture: string;
    point_capture: string;
  };
  pending: CaptureItem[];
  recent: CaptureItem[];
}

const POLL_INTERVAL_MS = 1200;
const ERROR_BACKOFF_MS = 3500;

const app = new App({ name: 'Spotbeam', version: '0.2.0' }, {});

let currentState: ContextStatePayload | null = null;
let currentRevision = '';
let autoSyncEnabled = true;
let lastSyncedKey = '';
let syncedCount = 0;
let pollInFlight = false;
let captureBusy = false;
let pollTimer: number | null = null;
let consecutiveErrors = 0;
let canUpdateModelContext = false;
let canCallServerTools = false;
let confirmClearHistory = false;
let clearHistoryBusy = false;

const elHotkeysHint = document.getElementById('hotkeys-hint')!;
const elBanner = document.getElementById('status-banner')!;
const elStatusTitle = document.getElementById('status-title')!;
const elStatusDetail = document.getElementById('status-detail')!;
const elToggleAuto = document.getElementById('toggle-auto-sync') as HTMLInputElement;
const elBtnResync = document.getElementById('btn-resync') as HTMLButtonElement;
const elBtnClearPending = document.getElementById('btn-clear-pending') as HTMLButtonElement;
const elBtnRefresh = document.getElementById('btn-refresh') as HTMLButtonElement;
const elBtnQuick = document.getElementById('btn-quick-capture') as HTMLButtonElement;
const elBtnPoint = document.getElementById('btn-point-capture') as HTMLButtonElement;
const elKbdQuick = document.getElementById('kbd-quick')!;
const elKbdPoint = document.getElementById('kbd-point')!;
const elEmptyKbdQuick = document.getElementById('empty-kbd-quick')!;
const elEmptyKbdPoint = document.getElementById('empty-kbd-point')!;
const elErrorBox = document.getElementById('error-box')!;
const elPendingSection = document.getElementById('pending-section')!;
const elPendingCount = document.getElementById('pending-count-badge')!;
const elPendingList = document.getElementById('pending-list')!;
const elRecentCount = document.getElementById('recent-count-badge')!;
const elBtnClearHistory = document.getElementById('btn-clear-history') as HTMLButtonElement;
const elClearHistoryConfirm = document.getElementById('clear-history-confirm')!;
const elBtnConfirmClearHistory = document.getElementById('btn-confirm-clear-history') as HTMLButtonElement;
const elBtnCancelClearHistory = document.getElementById('btn-cancel-clear-history') as HTMLButtonElement;
const elRecentList = document.getElementById('recent-list')!;
const elEmptyState = document.getElementById('empty-state')!;

function formatAge(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 5) return 'just now';
  if (s < 60) return `${s}s ago`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ago`;
  return `${Math.floor(m / 60)}h ago`;
}

function modeLabel(mode: string): string {
  switch (mode) {
    case 'point':
      return 'Point';
    case 'area_in_context':
      return 'Region';
    case 'interactive':
      return 'Selection';
    case 'screen':
      return 'Screen';
    default:
      return mode;
  }
}

function showError(msg: string | null): void {
  if (!msg) {
    elErrorBox.hidden = true;
    elErrorBox.textContent = '';
  } else {
    elErrorBox.hidden = false;
    elErrorBox.textContent = msg;
  }
}

function getAttachedCaptures(): CaptureItem[] {
  if (!currentState || !autoSyncEnabled) return [];
  return currentState.pending;
}

function buildContextContent(captures: CaptureItem[]): Array<{ type: 'text'; text: string }> {
  if (captures.length === 0) return [];
  const label =
    captures.length === 1 ? '🎯 spotbeam' : `🎯 spotbeam (${captures.length})`;
  return [{ type: 'text', text: label }];
}

async function syncChatContext(force = false): Promise<void> {
  const attached = getAttachedCaptures();
  const nextKey = attached.map((c) => c.id).join(',');

  if (!force && nextKey === lastSyncedKey) {
    return;
  }

  if (!canUpdateModelContext) {
    syncedCount = 0;
    renderBanner();
    return;
  }

  const content = buildContextContent(attached);
  try {
    await app.updateModelContext({ content });
    lastSyncedKey = nextKey;
    syncedCount = attached.length;
    showError(null);
  } catch (err) {
    showError(`Could not update chat box context chip: ${String(err)}`);
  }
  renderBanner();
}

function renderBanner(): void {
  const pendingCount = currentState?.pending.length ?? 0;
  const attached = getAttachedCaptures();
  const attachedCount = attached.length;

  elBanner.classList.remove('banner-idle', 'banner-active', 'banner-warn');

  if (!canUpdateModelContext) {
    elBanner.classList.add('banner-warn');
    elStatusTitle.textContent =
      pendingCount > 0
        ? `${pendingCount} new Spotbeam capture${pendingCount === 1 ? '' : 's'} queued`
        : 'Chat box chip unavailable in this view';
    elStatusDetail.textContent =
      'Open Spotbeam in a conversation side panel to display a live context chip above the chat box.';
    elBtnResync.hidden = true;
    elBtnClearPending.hidden = pendingCount === 0;
    return;
  }

  if (attachedCount > 0 && syncedCount > 0) {
    elBanner.classList.add('banner-active');
    elStatusTitle.textContent = `New Spotbeam context in chat box (${attachedCount})`;
    elStatusDetail.textContent =
      'A Spotbeam context chip is attached above your composer and will be sent with your next message.';
    elBtnResync.hidden = false;
    elBtnClearPending.hidden = false;
  } else if (pendingCount > 0 && !autoSyncEnabled) {
    elBanner.classList.add('banner-warn');
    elStatusTitle.textContent = `${pendingCount} pending capture${pendingCount === 1 ? '' : 's'} (chip paused)`;
    elStatusDetail.textContent =
      'Auto-indicate is paused. Enable it or click Attach to show the context chip in the chat box.';
    elBtnResync.hidden = true;
    elBtnClearPending.hidden = false;
  } else {
    elBanner.classList.add('banner-idle');
    elStatusTitle.textContent = 'Watching for new captures';
    elStatusDetail.textContent =
      'When you capture with a hotkey, a context chip will appear right in the current chat box.';
    elBtnResync.hidden = true;
    elBtnClearPending.hidden = true;
  }
}

function buildCaptureCard(item: CaptureItem, isPendingSection: boolean): HTMLElement {
  const card = document.createElement('article');
  card.className = 'card';
  if (isPendingSection) {
    card.classList.add('card-pending');
  }

  if (item.thumbnail_data_url) {
    const img = document.createElement('img');
    img.className = 'thumb';
    img.src = item.thumbnail_data_url;
    img.alt = `Spotbeam ${item.mode} capture ${item.id}`;
    card.appendChild(img);
  } else {
    const ph = document.createElement('div');
    ph.className = 'thumb thumb-placeholder';
    ph.textContent = `${item.width}×${item.height}`;
    card.appendChild(ph);
  }

  const body = document.createElement('div');
  body.className = 'card-body';

  const top = document.createElement('div');
  top.className = 'card-top';

  const pill = document.createElement('span');
  pill.className = `mode-pill ${isPendingSection ? 'mode-pill-pending' : ''}`;
  pill.textContent = isPendingSection
    ? `● ${modeLabel(item.mode)} · In chat box`
    : modeLabel(item.mode);

  const age = document.createElement('span');
  age.className = 'card-age';
  age.textContent = formatAge(item.age_seconds);

  top.appendChild(pill);
  top.appendChild(age);
  body.appendChild(top);

  const meta = document.createElement('div');
  meta.className = 'card-meta';
  const parts: string[] = [`${item.width}×${item.height}`];
  if (item.point) parts.push(`point (${item.point.x}, ${item.point.y})`);
  if (item.has_context_image) parts.push('+ context view');
  meta.textContent = parts.join(' · ');
  body.appendChild(meta);

  if (item.note) {
    const note = document.createElement('div');
    note.className = 'card-note';
    note.textContent = `“${item.note}”`;
    body.appendChild(note);
  }

  const actions = document.createElement('div');
  actions.className = 'card-actions';

  if (isPendingSection) {
    if (canCallServerTools) {
      const btnDismiss = document.createElement('button');
      btnDismiss.type = 'button';
      btnDismiss.className = 'btn btn-ghost btn-sm';
      btnDismiss.textContent = 'Dismiss';
      btnDismiss.title = 'Remove from chat box queue (keep in recent captures)';
      btnDismiss.addEventListener('click', () => {
        btnDismiss.disabled = true;
        void handleDismiss(item.id).finally(() => {
          btnDismiss.disabled = false;
        });
      });
      actions.appendChild(btnDismiss);
    }
  } else if (canCallServerTools) {
    const btnAttach = document.createElement('button');
    btnAttach.type = 'button';
    btnAttach.className = 'btn btn-ghost btn-sm';
    btnAttach.textContent = 'Attach to chat box';
    btnAttach.addEventListener('click', () => {
      btnAttach.disabled = true;
      void handleRequeue(item.id).finally(() => {
        btnAttach.disabled = false;
      });
    });
    actions.appendChild(btnAttach);
  }

  if (canCallServerTools) {
    const btnDelete = document.createElement('button');
    btnDelete.type = 'button';
    btnDelete.className = 'btn btn-danger-ghost btn-sm';
    btnDelete.textContent = 'Delete';
    btnDelete.title = 'Delete capture from disk';
    btnDelete.addEventListener('click', () => {
      btnDelete.disabled = true;
      void handleDeleteCapture(item.id).finally(() => {
        btnDelete.disabled = false;
      });
    });
    actions.appendChild(btnDelete);
  }

  if (actions.childElementCount > 0) {
    body.appendChild(actions);
  }

  card.appendChild(body);
  return card;
}

function renderLists(): void {
  if (!currentState) return;

  const qk = currentState.hotkeys?.quick_capture || 'Ctrl+Alt+S';
  const pk = currentState.hotkeys?.point_capture || 'Ctrl+Alt+A';
  elHotkeysHint.textContent = `Quick: ${qk} · Point: ${pk}`;
  elKbdQuick.textContent = qk;
  elKbdPoint.textContent = pk;
  elEmptyKbdQuick.textContent = qk;
  elEmptyKbdPoint.textContent = pk;

  const pendingIds = new Set(currentState.pending.map((c) => c.id));

  // Pending section
  elPendingList.innerHTML = '';
  elPendingCount.textContent = String(currentState.pending.length);
  elPendingSection.hidden = currentState.pending.length === 0;
  for (const item of currentState.pending) {
    elPendingList.appendChild(buildCaptureCard(item, true));
  }

  // Recent section (non-pending captures)
  const history = currentState.recent.filter((c) => !pendingIds.has(c.id));
  elRecentList.innerHTML = '';
  elRecentCount.textContent = String(history.length);
  for (const item of history) {
    elRecentList.appendChild(buildCaptureCard(item, false));
  }

  const hasAnyCaptures = currentState.pending.length > 0 || history.length > 0;
  if (!hasAnyCaptures) {
    confirmClearHistory = false;
  }
  elBtnClearHistory.hidden = !canCallServerTools || !hasAnyCaptures || confirmClearHistory;
  elClearHistoryConfirm.hidden = !canCallServerTools || !hasAnyCaptures || !confirmClearHistory;
  elBtnConfirmClearHistory.disabled = clearHistoryBusy;
  elBtnCancelClearHistory.disabled = clearHistoryBusy;

  elEmptyState.hidden = hasAnyCaptures;
  renderBanner();
}

async function applyPayload(payload: ContextStatePayload): Promise<void> {
  if (payload.unchanged) {
    return;
  }
  currentState = payload;
  currentRevision = payload.revision || '';
  renderLists();
  await syncChatContext(false);
}

async function pollOnce(forceFull = false): Promise<void> {
  if (!canCallServerTools || pollInFlight || captureBusy) return;
  pollInFlight = true;
  try {
    const args: Record<string, unknown> = {
      include_thumbnails: true,
      limit: 8,
    };
    if (!forceFull && currentRevision) {
      args.since_revision = currentRevision;
    }
    const res = await app.callServerTool({
      name: 'app_get_context_state',
      arguments: args,
    });
    if (res.isError) {
      consecutiveErrors += 1;
      const errText =
        (res.content?.find((b: any) => b.type === 'text') as any)?.text || 'Poll failed';
      showError(errText);
    } else {
      consecutiveErrors = 0;
      const sc = res.structuredContent as unknown as ContextStatePayload | undefined;
      if (sc) {
        await applyPayload(sc);
      }
    }
  } catch (err) {
    consecutiveErrors += 1;
    if (consecutiveErrors >= 3) {
      showError(`Connection warning: ${String(err)}`);
    }
  } finally {
    pollInFlight = false;
    scheduleNextPoll();
  }
}

function scheduleNextPoll(): void {
  if (pollTimer !== null) {
    window.clearTimeout(pollTimer);
    pollTimer = null;
  }
  const delay = consecutiveErrors > 0 ? ERROR_BACKOFF_MS : POLL_INTERVAL_MS;
  pollTimer = window.setTimeout(() => {
    void pollOnce(false);
  }, delay);
}

async function dismissOrDeleteCapture(
  captureId: string | undefined,
  deleteFiles: boolean,
  errorPrefix: string,
): Promise<boolean> {
  if (!canCallServerTools) return false;
  try {
    const args: Record<string, unknown> = {};
    if (captureId) args.capture_id = captureId;
    if (deleteFiles) args.delete_files = true;
    const res = await app.callServerTool({
      name: 'app_dismiss_pending',
      arguments: args,
    });
    if (res.isError) {
      const errText =
        (res.content?.find((b: any) => b.type === 'text') as any)?.text || errorPrefix;
      showError(errText);
      return false;
    }
    const sc = res.structuredContent as unknown as ContextStatePayload | undefined;
    if (sc) {
      await applyPayload(sc);
    } else {
      await pollOnce(true);
    }
    await syncChatContext(true);
    return true;
  } catch (err) {
    showError(`${errorPrefix}: ${String(err)}`);
    return false;
  }
}

async function handleDismiss(captureId?: string): Promise<void> {
  await dismissOrDeleteCapture(captureId, false, 'Failed to dismiss capture');
}

async function handleDeleteCapture(captureId: string): Promise<void> {
  await dismissOrDeleteCapture(captureId, true, 'Failed to delete capture');
}

async function handleClearHistory(): Promise<void> {
  if (!canCallServerTools || clearHistoryBusy) return;
  clearHistoryBusy = true;
  renderLists();
  try {
    const ok = await dismissOrDeleteCapture(undefined, true, 'Failed to clear history');
    if (ok) {
      confirmClearHistory = false;
    }
  } finally {
    clearHistoryBusy = false;
    renderLists();
  }
}

async function handleRequeue(captureId: string): Promise<void> {
  if (!canCallServerTools) return;
  try {
    if (!autoSyncEnabled) {
      autoSyncEnabled = true;
      elToggleAuto.checked = true;
    }
    const res = await app.callServerTool({
      name: 'app_requeue_capture',
      arguments: { capture_id: captureId },
    });
    const sc = res.structuredContent as unknown as ContextStatePayload | undefined;
    if (sc) {
      await applyPayload(sc);
    } else {
      await pollOnce(true);
    }
    await syncChatContext(true);
  } catch (err) {
    showError(`Failed to attach capture: ${String(err)}`);
  }
}

async function handleTriggerCapture(mode: 'quick' | 'point'): Promise<void> {
  if (!canCallServerTools || captureBusy) return;
  captureBusy = true;
  elBtnQuick.disabled = true;
  elBtnPoint.disabled = true;
  showError(null);
  try {
    const res = await app.callServerTool({
      name: 'app_trigger_capture',
      arguments: { mode },
    });
    if (res.isError) {
      const errText =
        (res.content?.find((b: any) => b.type === 'text') as any)?.text || 'Capture failed';
      showError(errText);
    } else {
      const sc = res.structuredContent as unknown as ContextStatePayload | undefined;
      if (sc) {
        await applyPayload(sc);
      } else {
        await pollOnce(true);
      }
    }
  } catch (err) {
    showError(`Capture failed: ${String(err)}`);
  } finally {
    captureBusy = false;
    elBtnQuick.disabled = false;
    elBtnPoint.disabled = false;
    scheduleNextPoll();
  }
}

elToggleAuto.addEventListener('change', () => {
  autoSyncEnabled = elToggleAuto.checked;
  renderBanner();
  void syncChatContext(true);
});

elBtnResync.addEventListener('click', () => {
  void syncChatContext(true);
});

elBtnClearPending.addEventListener('click', () => {
  void handleDismiss(undefined);
});

elBtnClearHistory.addEventListener('click', () => {
  confirmClearHistory = true;
  renderLists();
});

elBtnCancelClearHistory.addEventListener('click', () => {
  confirmClearHistory = false;
  renderLists();
});

elBtnConfirmClearHistory.addEventListener('click', () => {
  void handleClearHistory();
});

elBtnRefresh.addEventListener('click', () => {
  void pollOnce(true);
});

elBtnQuick.addEventListener('click', () => {
  void handleTriggerCapture('quick');
});

elBtnPoint.addEventListener('click', () => {
  void handleTriggerCapture('point');
});

// Register handlers BEFORE connect() so no notification is missed.
app.ontoolinput = () => {
  renderBanner();
};

app.ontoolresult = (result) => {
  const sc = (result as any)?.structuredContent as ContextStatePayload | undefined;
  if (sc) {
    void applyPayload(sc);
  }
};

app.onhostcontextchanged = (ctx) => {
  if (ctx.theme) applyDocumentTheme(ctx.theme);
  if (ctx.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
};

async function init(): Promise<void> {
  try {
    await app.connect();

    const ctx = app.getHostContext();
    if (ctx?.theme) applyDocumentTheme(ctx.theme);
    if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);

    const caps = app.getHostCapabilities();
    canUpdateModelContext = Boolean(caps?.updateModelContext);
    canCallServerTools = Boolean(caps?.serverTools);

    elBtnQuick.disabled = !canCallServerTools;
    elBtnPoint.disabled = !canCallServerTools;

    renderBanner();

    if (canCallServerTools) {
      await pollOnce(true);
    }
  } catch (err) {
    elStatusTitle.textContent = 'Connection error';
    elStatusDetail.textContent = 'Could not connect to Antigravity host.';
    showError(`Spotbeam panel init failed: ${String(err)}`);
  }
}

void init();
