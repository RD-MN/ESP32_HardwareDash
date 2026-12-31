import { useEffect, useRef, useState } from 'preact/hooks';
import { api, UnauthorizedError } from '../api';
import type { SdFileEntry } from '../types';

type LogKind = 'telemetry' | 'events';

interface TelemetryRow {
  unixTs: number;
  cpuPct: number;
  cpuTemp: string;
  cpuW: number;
  gpuPct: number;
  gpuTemp: string;
  gpuW: number;
  fps: number;
  ramMb: number;
  vramMb: number;
  downBps: number;
  upBps: number;
}

interface EventRow {
  unixTs: number;
  level: string;
  message: string;
}

function formatLocalTime(unixTs: number): string {
  if (!unixTs || Number.isNaN(unixTs)) return 'Unsynced';
  return new Date(unixTs * 1000).toLocaleString();
}

function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '0 Kbps';
  const mbps = bps / 1_000_000;
  if (mbps >= 1) return `${mbps >= 100 ? Math.round(mbps) : mbps.toFixed(1)} Mbps`;
  return `${Math.round(bps / 1000)} Kbps`;
}

function parseTelemetryCsv(raw: string): TelemetryRow[] {
  const rows: TelemetryRow[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('unix_ts')) continue;
    const cols = trimmed.split(',');
    if (cols.length < 12) continue;
    rows.push({
      unixTs: Number(cols[0]) || 0,
      cpuPct: Number(cols[1]) || 0,
      cpuTemp: cols[2] || '0',
      cpuW: Number(cols[3]) || 0,
      gpuPct: Number(cols[4]) || 0,
      gpuTemp: cols[5] || '0',
      gpuW: Number(cols[6]) || 0,
      fps: Number(cols[7]) || 0,
      ramMb: Number(cols[8]) || 0,
      vramMb: Number(cols[9]) || 0,
      downBps: Number(cols[10]) || 0,
      upBps: Number(cols[11]) || 0,
    });
  }
  return rows.reverse();
}

function parseEventsLog(raw: string): EventRow[] {
  const rows: EventRow[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const m = trimmed.match(/^\[(\d+)\]\s+\[([A-Za-z]+)\]\s+(.*)$/);
    if (m) {
      rows.push({
        unixTs: Number(m[1]) || 0,
        level: m[2].toUpperCase(),
        message: m[3],
      });
    } else {
      rows.push({ unixTs: 0, level: 'INFO', message: trimmed });
    }
  }
  return rows.reverse();
}

function levelColor(level: string): string {
  if (level === 'ERR' || level === 'ERROR') return 'var(--err)';
  if (level === 'WARN' || level === 'WARNING') return 'var(--warn)';
  return 'var(--accent)';
}

const PAGE_SIZE = 200;
const DEFAULT_TAIL_BYTES = 65536;

export function LogViewerTab() {
  const [logKind, setLogKind] = useState<LogKind | null>(null);
  const [files, setFiles] = useState<SdFileEntry[]>([]);
  const [selectedFile, setSelectedFile] = useState<string>('');
  const [telemRows, setTelemRows] = useState<TelemetryRow[]>([]);
  const [eventRows, setEventRows] = useState<EventRow[]>([]);
  const [page, setPage] = useState(0);
  const [loadingList, setLoadingList] = useState(false);
  const [loadingContent, setLoadingContent] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [hasLoaded, setHasLoaded] = useState(false);
  const [isTruncated, setIsTruncated] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const loadedOffsetRef = useRef(0);
  const inFlightRef = useRef(false);
  const reqIdRef = useRef(0);
  const abortRef = useRef<AbortController | null>(null);
  const listReqIdRef = useRef(0);
  const listAbortRef = useRef<AbortController | null>(null);

  const cancelListPending = () => {
    listReqIdRef.current += 1;
    listAbortRef.current?.abort();
    listAbortRef.current = null;
  };

  const cancelPending = () => {
    reqIdRef.current += 1;
    abortRef.current?.abort();
    abortRef.current = null;
    inFlightRef.current = false;
  };

  useEffect(() => () => {
    cancelListPending();
    cancelPending();
  }, []);

  const filterFiles = (all: SdFileEntry[], kind: LogKind): SdFileEntry[] => {
    if (kind === 'telemetry') {
      return all
        .filter((f) => f.n.startsWith('log_') && f.n.endsWith('.csv'))
        .sort((a, b) => b.n.localeCompare(a.n));
    }
    return all
      .filter((f) => f.n === 'events.log' || f.n === 'events.prev.log')
      .sort((a, b) => a.n.localeCompare(b.n));
  };

  const refreshList = async (kind: LogKind) => {
    cancelListPending();
    const listReqId = ++listReqIdRef.current;
    const ctrl = new AbortController();
    listAbortRef.current = ctrl;
    setLoadingList(true);
    setErr(null);
    try {
      const all = await api.sdLogs(ctrl.signal);
      if (listReqId !== listReqIdRef.current) return;
      setFiles(all);
      const filtered = filterFiles(all, kind);
      setSelectedFile((prev) =>
        filtered.some((f) => f.n === prev) ? prev : (filtered[0]?.n ?? '')
      );
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return;
      if (listReqId !== listReqIdRef.current) return;
      if (!(e instanceof UnauthorizedError)) {
        setErr(e instanceof Error ? e.message : 'Failed to list SD logs');
      }
    } finally {
      if (listAbortRef.current === ctrl) listAbortRef.current = null;
      if (listReqId === listReqIdRef.current) setLoadingList(false);
    }
  };

  const selectKind = async (kind: LogKind) => {
    cancelPending();
    cancelListPending();
    setLogKind(kind);
    setHasLoaded(false);
    setIsTruncated(false);
    loadedOffsetRef.current = 0;
    setLoadingContent(false);
    setTelemRows([]);
    setEventRows([]);
    setPage(0);
    await refreshList(kind);
  };

  const fetchLogContent = async (
    kind: LogKind,
    file: string,
    mode: 'tail' | 'full' | 'delta'
  ) => {
    if (!file || inFlightRef.current) return;
    inFlightRef.current = true;
    const silent = mode === 'delta';
    const reqId = ++reqIdRef.current;
    const ctrl = new AbortController();
    abortRef.current = ctrl;
    if (!silent) {
      setLoadingContent(true);
      setErr(null);
      setPage(0);
    }
    try {
      let res =
        mode === 'delta'
          ? await api.sdReadText(file, { offset: loadedOffsetRef.current, signal: ctrl.signal })
          : mode === 'tail'
            ? await api.sdReadText(file, { tail: DEFAULT_TAIL_BYTES, signal: ctrl.signal })
            : await api.sdReadText(file, { signal: ctrl.signal });
      if (reqId !== reqIdRef.current) return;

      if (mode === 'delta' && res.fileSize < loadedOffsetRef.current) {
        res = await api.sdReadText(file, { tail: DEFAULT_TAIL_BYTES, signal: ctrl.signal });
        if (reqId !== reqIdRef.current) return;
        loadedOffsetRef.current = res.fileSize;
        setIsTruncated(res.startOffset > 0);
        if (kind === 'telemetry') {
          setTelemRows(parseTelemetryCsv(res.text));
          setEventRows([]);
        } else {
          setEventRows(parseEventsLog(res.text));
          setTelemRows([]);
        }
      } else if (mode === 'delta') {
        loadedOffsetRef.current = Math.max(loadedOffsetRef.current, res.fileSize);
        if (res.text.length > 0) {
          if (kind === 'telemetry') {
            const added = parseTelemetryCsv(res.text);
            if (added.length > 0) setTelemRows((prev) => [...added, ...prev]);
          } else {
            const added = parseEventsLog(res.text);
            if (added.length > 0) setEventRows((prev) => [...added, ...prev]);
          }
        }
      } else {
        loadedOffsetRef.current = res.fileSize;
        setIsTruncated(res.startOffset > 0);
        if (kind === 'telemetry') {
          setTelemRows(parseTelemetryCsv(res.text));
          setEventRows([]);
        } else {
          setEventRows(parseEventsLog(res.text));
          setTelemRows([]);
        }
      }
      setErr(null);
      setHasLoaded(true);
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return;
      if (reqId !== reqIdRef.current) return;
      if (!(e instanceof UnauthorizedError)) {
        setErr(e instanceof Error ? e.message : 'Failed to load log file');
      }
    } finally {
      if (abortRef.current === ctrl) abortRef.current = null;
      if (reqId === reqIdRef.current) {
        inFlightRef.current = false;
        if (!silent) setLoadingContent(false);
      }
    }
  };

  const loadSelectedFile = async () => {
    if (!logKind || !selectedFile) return;
    await fetchLogContent(logKind, selectedFile, 'tail');
  };

  const loadFullFile = async () => {
    if (!logKind || !selectedFile) return;
    await fetchLogContent(logKind, selectedFile, 'full');
  };

  const downloadSelectedFile = async () => {
    if (!selectedFile) return;
    setDownloading(true);
    setErr(null);
    try {
      await api.sdDownloadFile(selectedFile);
    } catch (e) {
      if (!(e instanceof UnauthorizedError)) {
        setErr(e instanceof Error ? e.message : 'Failed to download log file');
      }
    } finally {
      setDownloading(false);
    }
  };

  useEffect(() => {
    if (!autoRefresh || !hasLoaded || !logKind || !selectedFile) return;
    let cancelled = false;
    let timerId: number | null = null;

    const scheduleNext = () => {
      if (cancelled) return;
      timerId = window.setTimeout(async () => {
        if (cancelled) return;
        if (!document.hidden && !inFlightRef.current) {
          await fetchLogContent(logKind, selectedFile, 'delta');
        }
        scheduleNext();
      }, 5000);
    };

    scheduleNext();
    return () => {
      cancelled = true;
      if (timerId !== null) window.clearTimeout(timerId);
    };
  }, [autoRefresh, hasLoaded, logKind, selectedFile]);

  const visibleFiles = logKind ? filterFiles(files, logKind) : [];
  const totalCount = logKind === 'telemetry' ? telemRows.length : eventRows.length;
  const pageCount = Math.max(1, Math.ceil(totalCount / PAGE_SIZE));
  const safePage = Math.min(page, pageCount - 1);
  const startIdx = safePage * PAGE_SIZE;
  const shownTelem = telemRows.slice(startIdx, startIdx + PAGE_SIZE);
  const shownEvents = eventRows.slice(startIdx, startIdx + PAGE_SIZE);

  return (
    <div class="card">
      <div class="card-title">
        <h1 class="card-heading">SD Card Logs</h1>
        <div class="row">
          <button
            type="button"
            class={`btn ${logKind === 'telemetry' ? 'primary' : ''}`}
            aria-pressed={logKind === 'telemetry'}
            onClick={() => selectKind('telemetry')}
          >
            Telemetry
          </button>
          <button
            type="button"
            class={`btn ${logKind === 'events' ? 'primary' : ''}`}
            aria-pressed={logKind === 'events'}
            onClick={() => selectKind('events')}
          >
            Events
          </button>
        </div>
      </div>

      {!logKind ? (
        <div style={{ padding: '28px', textAlign: 'center', color: 'var(--muted)', fontSize: '13.5px' }}>
          Choose Telemetry or Events to browse logs on the microSD card.
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
          <div class="row">
            <label htmlFor="sd-log-file" class="visually-hidden">Log file</label>
            <select
              id="sd-log-file"
              value={selectedFile}
              onChange={(e) => {
                cancelPending();
                setSelectedFile((e.target as HTMLSelectElement).value);
                setHasLoaded(false);
                setIsTruncated(false);
                loadedOffsetRef.current = 0;
                setLoadingContent(false);
                setTelemRows([]);
                setEventRows([]);
                setPage(0);
              }}
              style={{ flex: '1 1 200px', minWidth: '180px' }}
              disabled={loadingList || visibleFiles.length === 0}
            >
              {visibleFiles.length === 0 ? (
                <option value="">No {logKind} files found</option>
              ) : (
                visibleFiles.map((f) => (
                  <option key={f.n} value={f.n}>
                    {f.n} ({(f.b / 1024).toFixed(1)} KB)
                  </option>
                ))
              )}
            </select>
            <button
              type="button"
              class="btn"
              disabled={loadingList}
              onClick={() => refreshList(logKind)}
            >
              {loadingList ? 'Listing...' : 'Refresh List'}
            </button>
            <button
              type="button"
              class="btn primary"
              disabled={loadingContent || !selectedFile}
              onClick={loadSelectedFile}
            >
              {loadingContent ? 'Loading...' : 'Load'}
            </button>
            <button
              type="button"
              class="btn"
              disabled={downloading || !selectedFile}
              onClick={downloadSelectedFile}
            >
              {downloading
                ? 'Downloading...'
                : selectedFile.endsWith('.csv')
                  ? 'Download CSV'
                  : 'Download Log'}
            </button>
            {hasLoaded && isTruncated && (
              <>
                <button
                  type="button"
                  class="btn"
                  disabled={loadingContent || !selectedFile}
                  onClick={loadFullFile}
                >
                  Load Full File
                </button>
                <span class="pill">Latest 64 KB</span>
              </>
            )}
            <label htmlFor="sd-auto-refresh" class="row" style={{ gap: '6px', fontSize: '12.5px', color: 'var(--muted)', cursor: 'pointer' }}>
              <input
                id="sd-auto-refresh"
                type="checkbox"
                checked={autoRefresh}
                onChange={(e) => setAutoRefresh((e.target as HTMLInputElement).checked)}
              />
              Auto-refresh (5s)
            </label>
            {totalCount > 0 && (
              <span class="pill">
                {totalCount} {logKind === 'telemetry' ? 'samples' : 'events'}
              </span>
            )}
          </div>

          {err && (
            <div role="alert" style={{ color: 'var(--err)', fontSize: '13px' }}>{err}</div>
          )}

          {logKind === 'telemetry' && telemRows.length > 0 && (
            <div class="table-scroll">
              <table class="sensor-table">
                <thead>
                  <tr>
                    <th scope="col">Time</th>
                    <th scope="col">CPU</th>
                    <th scope="col">GPU</th>
                    <th scope="col">FPS</th>
                    <th scope="col">RAM / VRAM</th>
                    <th scope="col">Down / Up</th>
                  </tr>
                </thead>
                <tbody>
                  {shownTelem.map((r, idx) => (
                    <tr key={`${r.unixTs}-${idx}`}>
                      <td class="mono" style={{ fontSize: '12px', whiteSpace: 'nowrap' }}>
                        {formatLocalTime(r.unixTs)}
                      </td>
                      <td class="mono" style={{ whiteSpace: 'nowrap' }}>
                        {r.cpuPct}% / {r.cpuTemp}°C / {r.cpuW}W
                      </td>
                      <td class="mono" style={{ whiteSpace: 'nowrap' }}>
                        {r.gpuPct}% / {r.gpuTemp}°C / {r.gpuW}W
                      </td>
                      <td class="mono" style={{ whiteSpace: 'nowrap' }}>{r.fps}</td>
                      <td class="mono" style={{ whiteSpace: 'nowrap' }}>
                        {r.ramMb} / {r.vramMb} MB
                      </td>
                      <td class="mono" style={{ whiteSpace: 'nowrap' }}>
                        <span style={{ color: 'var(--net-down)' }}>↓ {formatSpeed(r.downBps)}</span>
                        {' / '}
                        <span style={{ color: 'var(--net-up)' }}>↑ {formatSpeed(r.upBps)}</span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {logKind === 'events' && eventRows.length > 0 && (
            <div class="table-scroll">
              <table class="sensor-table">
                <thead>
                  <tr>
                    <th scope="col">Time</th>
                    <th scope="col">Level</th>
                    <th scope="col">Message</th>
                  </tr>
                </thead>
                <tbody>
                  {shownEvents.map((ev, idx) => (
                    <tr key={`${ev.unixTs}-${idx}`}>
                      <td class="mono" style={{ fontSize: '12px', whiteSpace: 'nowrap' }}>
                        {formatLocalTime(ev.unixTs)}
                      </td>
                      <td>
                        <span
                          class="pill mono"
                          style={{
                            padding: '2px 8px',
                            fontSize: '11px',
                            color: levelColor(ev.level),
                            borderColor: levelColor(ev.level),
                          }}
                        >
                          {ev.level}
                        </span>
                      </td>
                      <td class="mono" style={{ fontSize: '12.5px', whiteSpace: 'nowrap' }}>{ev.message}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {totalCount > PAGE_SIZE && (
            <div class="row" style={{ justifyContent: 'space-between' }}>
              <button
                type="button"
                class="btn"
                disabled={safePage === 0}
                onClick={() => setPage((p) => Math.max(0, p - 1))}
              >
                Previous
              </button>
              <span class="pill mono">
                Page {safePage + 1} of {pageCount} ({startIdx + 1}-{Math.min(startIdx + PAGE_SIZE, totalCount)} of {totalCount})
              </span>
              <button
                type="button"
                class="btn"
                disabled={safePage + 1 >= pageCount}
                onClick={() => setPage((p) => Math.min(pageCount - 1, p + 1))}
              >
                Next
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
