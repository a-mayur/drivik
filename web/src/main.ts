import { LitElement, html, nothing, svg, type TemplateResult } from 'lit';
import { Directive, directive, type ElementPart } from 'lit/directive.js';
import { keyed } from 'lit/directives/keyed.js';

type Role = 'admin' | 'user' | 'readonly';

interface User {
  id: string;
  username: string;
  display_name: string;
  role: Role;
  disabled: boolean;
  must_change_password: boolean;
}

interface Item {
  id: string;
  owner_id: string;
  owner_name: string;
  parent_id: string | null;
  kind: 'folder' | 'file';
  name: string;
  size: number;
  created_at: string;
  updated_at: string;
  trashed_at: string | null;
  /** Only in search results, Recent and Starred. */
  parent_name?: string | null;
  can_write?: boolean;
}

type ItemRole = 'viewer' | 'editor' | 'owner';

interface Listing {
  owner: { id: string; display_name: string };
  folder: Item | null;
  path: { id: string; name: string }[];
  items: Item[];
  can_write: boolean;
  role: ItemRole;
  admin_view: boolean;
}

interface SharedItem extends Item {
  role: 'viewer' | 'editor';
  shared_by: string | null;
  shared_at: string;
}

interface Grant {
  user_id: string;
  username: string;
  display_name: string;
  role: 'viewer' | 'editor';
  granted_by: string | null;
  created_at: string;
  from_id: string | null;
  from_name: string | null;
}

interface AccessRow {
  item_id: string;
  item_name: string;
  kind: 'folder' | 'file';
  owner_id: string;
  owner_name: string;
  user_id: string;
  username: string;
  display_name: string;
  role: 'viewer' | 'editor';
  granted_by: string | null;
  created_at: string;
}

type LinkAccess = 'view' | 'download' | 'edit' | 'file_drop';

interface LinkView {
  id: string;
  item_id: string;
  item_name: string;
  item_kind: 'folder' | 'file';
  access: LinkAccess;
  expires_at: string;
  has_password: boolean;
  max_downloads: number | null;
  downloads: number;
  reason: string;
  status: 'pending' | 'active' | 'rejected' | 'revoked' | 'expired' | 'exhausted';
  revision: number;
  created_by: string;
  created_at: string;
  reviewed_by: string | null;
  reviewed_at: string | null;
  review_note: string | null;
  self_approved: boolean;
  token: string | null;
  owner_name: string;
  path: string;
  files: number;
  total_bytes: number;
}

interface LinkInfo {
  needs_password: boolean;
  name: string | null;
  kind: 'folder' | 'file' | null;
  access: LinkAccess | null;
  item_id: string | null;
  size: number | null;
  expires_at: string | null;
  download_limit: number | null;
  can_preview: boolean;
}

interface PublicItem {
  id: string;
  kind: 'folder' | 'file';
  name: string;
  size: number;
  updated_at: string;
}

interface PublicListing {
  path: { id: string; name: string }[];
  items: PublicItem[];
}

interface PreviewInfo {
  view: 'pages' | 'video' | 'audio' | 'text' | 'none';
  pages: number;
}

interface Viewer {
  files: Pick<Item, 'id' | 'name' | 'size'>[];
  at: number;
  /** '/items' for the signed-in user, or a share link's item path. */
  base: string;
  download: boolean;
  info: PreviewInfo | null;
  text: string;
  truncated: boolean;
  error: string;
  unplayable: boolean;
  /** What had the focus before, to give it back on close. */
  opener: Element | null;
}

interface ActivityEntry {
  at: string;
  who: string;
  action: string;
  old_name: string | null;
  shared_with: string | null;
  file: string | null;
}

interface SessionInfo {
  id: string;
  created_at: string;
  last_seen: string;
  ip: string | null;
  user_agent: string | null;
  current: boolean;
}

interface AppPassword {
  id: string;
  name: string;
  read_only: boolean;
  created_at: string;
  last_used: string | null;
  last_ip: string | null;
}

interface UserRow extends User {
  locked_until: string | null;
  last_active: string | null;
  created_at: string;
  used_bytes: number;
  files: number;
}

interface Overview {
  used_bytes: number;
  free_bytes: number;
  total_bytes: number;
  files: number;
  folders: number;
  users_active: number;
  users_disabled: number;
  uploads_in_progress: number;
  links_pending: number;
  links_active: number;
  jobs_queued: number;
  jobs_running: number;
  old_version_bytes: number;
  hw_missing: string | null;
  tls_self_signed: boolean;
  version: string;
}

interface Settings {
  trash_days: number;
  audit_days: number;
  session_idle_hours: number;
  link_max_days: number;
  link_password_required: boolean;
  shrink_enabled: boolean;
  shrink_default_level: Level;
  original_policy: 'keep' | 'replace' | 'keep_days';
  original_keep_days: number;
  strip_metadata: boolean;
  shrink_generic_zstd: boolean;
  shrink_workers: number;
  hw_accel: string;
  webdav_enabled: boolean;
  version_keep_days: number;
  version_keep_count: number;
  /** Hardware encoders found when the server started. */
  hw_detected?: string[];
}

type Level = 'low' | 'medium' | 'high' | 'extra';

interface ShrinkOptions {
  enabled: boolean;
  default_level: Level;
}

type JobStatus = 'queued' | 'running' | 'done' | 'no_gain' | 'failed' | 'cancelled';

interface JobView {
  id: string;
  item_id: string;
  item_name: string;
  owner_name: string;
  requested_by: string | null;
  level: Level;
  status: JobStatus;
  progress: number;
  note: string | null;
  original_size: number;
  output_size: number | null;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
}

interface ShrinkState {
  job: JobView | null;
  shrunk: {
    original_size: number;
    original_name: string | null;
    level: Level | null;
    note: string | null;
    original_kept: boolean;
    keep_until: string | null;
  } | null;
}

interface FileVersion {
  id: string;
  /** The file's name while this version was current. */
  name: string;
  size: number;
  created_at: string;
  by_id: string | null;
  by_name: string | null;
  current: boolean;
  kind: 'original' | 'shrunk' | null;
  keep_until: string | null;
}

interface AuditRow {
  id: number;
  at: string;
  actor: string;
  ip: string | null;
  user_agent: string | null;
  action: string;
  target: string;
  result: string;
  details: unknown;
}

interface UploadState {
  id: string;
  size: number;
  received: number;
  chunk_size: number;
}

type Conflict = 'fail' | 'rename' | 'replace';

interface Upload {
  key: number;
  /** '/uploads' for the signed-in user, or a share link's upload path. */
  base: string;
  file: File;
  name: string;
  parentId: string | null;
  ownerId: string;
  conflict: Conflict;
  /** Level to shrink the file at once it is uploaded, or '' for none. */
  shrink: Level | '';
  shrinkNote: string;
  id: string | null;
  sent: number;
  status: 'waiting' | 'uploading' | 'done' | 'failed' | 'cancelled';
  error: string;
  abort: AbortController | null;
}

interface Snack {
  key: number;
  text: string;
  error: boolean;
  action?: { label: string; run: () => void };
}

interface AuditFilter {
  actor: string;
  action: string;
  result: string;
  from: string;
  to: string;
}

class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

async function api<T>(method: string, path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = { 'X-Drivik': '1' };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const res = await fetch('/api/v1' + path, {
    method,
    headers,
    credentials: 'same-origin',
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  const data = text ? JSON.parse(text) : undefined;
  if (!res.ok) {
    throw new ApiError(res.status, data?.code ?? 'ERROR', data?.message ?? `Request failed (${res.status}).`);
  }
  return data as T;
}

const PIECE = 8 * 1024 * 1024;

const P: Record<string, string> = {
  share: 'M18 16.08c-.76 0-1.44.3-1.96.77L8.91 12.7c.05-.23.09-.46.09-.7s-.04-.47-.09-.7l7.05-4.11c.54.5 1.25.81 2.04.81 1.66 0 3-1.34 3-3s-1.34-3-3-3-3 1.34-3 3c0 .24.04.47.09.7L8.04 9.81C7.5 9.31 6.79 9 6 9c-1.66 0-3 1.34-3 3s1.34 3 3 3c.79 0 1.5-.31 2.04-.81l7.12 4.16c-.05.21-.08.43-.08.65 0 1.61 1.31 2.92 2.92 2.92s2.92-1.31 2.92-2.92-1.31-2.92-2.92-2.92z',
  link: 'M3.9 12c0-1.71 1.39-3.1 3.1-3.1h4V7H7c-2.76 0-5 2.24-5 5s2.24 5 5 5h4v-1.9H7c-1.71 0-3.1-1.39-3.1-3.1zM8 13h8v-2H8v2zm9-6h-4v1.9h4c1.71 0 3.1 1.39 3.1 3.1s-1.39 3.1-3.1 3.1h-4V17h4c2.76 0 5-2.24 5-5s-2.24-5-5-5z',
  shared: 'M20 6h-8l-2-2H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm-5 3c1.1 0 2 .9 2 2s-.9 2-2 2-2-.9-2-2 .9-2 2-2zm4 8h-8v-1c0-1.33 2.67-2 4-2s4 .67 4 2v1z',
  folder: 'M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z',
  doc: 'M14 2H6c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V8l-6-6zm2 16H8v-2h8v2zm0-4H8v-2h8v2zm-3-5V3.5L18.5 9H13z',
  image: 'M21 19V5c0-1.1-.9-2-2-2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2zM8.5 13.5l2.5 3.01L14.5 12l4.5 6H5l3.5-4.5z',
  video: 'M18 4l2 4h-3l-2-4h-2l2 4h-3l-2-4H8l2 4H7L5 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V4h-4z',
  audio: 'M12 3v10.55c-.59-.34-1.27-.55-2-.55-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4V7h4V3h-6z',
  archive: 'M20 6h-8l-2-2H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm-2 6h-2v2h2v2h-2v2h-2v-2h2v-2h-2v-2h2v-2h-2V8h2v2h2v2z',
  code: 'M9.4 16.6L4.8 12l4.6-4.6L8 6l-6 6 6 6 1.4-1.4zm5.2 0l4.6-4.6-4.6-4.6L16 6l6 6-6 6-1.4-1.4z',
  home: 'M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z',
  trash: 'M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z',
  add: 'M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z',
  star: 'M12 17.27L18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21z',
  clock: 'M11.99 2C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8zm.5-13H11v6l5.25 3.15.75-1.23-4.5-2.67z',
  back: 'M15.41 7.41L14 6l-6 6 6 6 1.41-1.41L10.83 12z',
  search: 'M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z',
  more: 'M12 8c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm0 2c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm0 6c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z',
  grid: 'M3 3v8h8V3H3zm6 6H5V5h4v4zm-6 4v8h8v-8H3zm6 6H5v-4h4v4zm4-16v8h8V3h-8zm6 6h-4V5h4v4zm-6 4v8h8v-8h-8zm6 6h-4v-4h4v4z',
  list: 'M3 13h2v-2H3v2zm0 4h2v-2H3v2zm0-8h2V7H3v2zm4 4h14v-2H7v2zm0 4h14v-2H7v2zM7 7v2h14V7H7z',
  info: 'M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-6h2v6zm0-8h-2V7h2v2z',
  close: 'M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z',
  check: 'M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z',
  upload: 'M9 16h6v-6h4l-7-7-7 7h4zm-4 2h14v2H5z',
  download: 'M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z',
  lock: 'M18 8h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm-6 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zm3.1-9H8.9V6c0-1.71 1.39-3.1 3.1-3.1 1.71 0 3.1 1.39 3.1 3.1v2z',
  shield: 'M12 1L3 5v6c0 5.55 3.84 10.74 9 12 5.16-1.26 9-6.45 9-12V5l-9-4z',
  dark: 'M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9 9-4.03 9-9c0-.46-.04-.92-.1-1.36-.98 1.37-2.58 2.26-4.4 2.26-2.98 0-5.4-2.42-5.4-5.4 0-1.81.89-3.42 2.26-4.4-.44-.06-.9-.1-1.36-.1z',
  personadd: 'M15 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm-9-2V7H4v3H1v2h3v3h2v-3h3v-2H6zm9 4c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z',
  history: 'M13 3c-4.97 0-9 4.03-9 9H1l3.89 3.89.07.14L9 12H6c0-3.87 3.13-7 7-7s7 3.13 7 7-3.13 7-7 7c-1.93 0-3.68-.79-4.94-2.06l-1.42 1.42C8.27 19.99 10.51 21 13 21c4.97 0 9-4.03 9-9s-4.03-9-9-9zm-1 5v5l4.28 2.54.72-1.21-3.5-2.08V8H12z',
  settings: 'M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z',
  dashboard: 'M3 13h8V3H3v10zm0 8h8v-6H3v6zm10 0h8V11h-8v10zm0-18v6h8V3h-8z',
  people: 'M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z',
  eye: 'M12 4.5C7 4.5 2.73 7.61 1 12c1.73 4.39 6 7.5 11 7.5s9.27-3.11 11-7.5c-1.73-4.39-6-7.5-11-7.5zM12 17c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5zm0-8c-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3-1.34-3-3-3z',
  chev: 'M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z',
  logout: 'M17 7l-1.41 1.41L18.17 11H8v2h10.17l-2.58 2.58L17 17l5-5zM4 5h8V3H4c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h8v-2H4V5z',
  newfolder: 'M20 6h-8l-2-2H4c-1.11 0-1.99.89-1.99 2L2 18c0 1.11.89 2 2 2h16c1.11 0 2-.89 2-2V8c0-1.11-.89-2-2-2zm-1 8h-3v3h-2v-3h-3v-2h3V9h2v3h3v2z',
  edit: 'M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04c.39-.39.39-1.02 0-1.41l-2.34-2.34c-.39-.39-1.02-.39-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z',
  copy: 'M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z',
  storage: 'M2 20h20v-4H2v4zm2-3h2v2H4v-2zM2 4v4h20V4H2zm4 3H4V5h2v2zm-4 7h20v-4H2v4zm2-3h2v2H4v-2z',
  restore: 'M13 3c-4.97 0-9 4.03-9 9H1l3.89 3.89.07.14L9 12H6c0-3.87 3.13-7 7-7s7 3.13 7 7-3.13 7-7 7c-1.93 0-3.68-.79-4.94-2.06l-1.42 1.42C8.27 19.99 10.51 21 13 21c4.97 0 9-4.03 9-9s-4.03-9-9-9z',
  move: 'M20 6h-8l-2-2H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm-6 12v-3h-4v-4h4V8l5 5-5 5z',
  devices: 'M4 6h18V4H4c-1.1 0-2 .9-2 2v11H0v3h14v-3H4V6zm19 2h-6c-.55 0-1 .45-1 1v10c0 .55.45 1 1 1h6c.55 0 1-.45 1-1V9c0-.55-.45-1-1-1zm-1 9h-4v-7h4v7z',
  key: 'M12.65 10C11.83 7.67 9.61 6 7 6c-3.31 0-6 2.69-6 6s2.69 6 6 6c2.61 0 4.83-1.67 5.65-4H17v4h4v-4h2v-4H12.65zM7 14c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2z',
  warn: 'M1 21h22L12 2 1 21zm12-3h-2v-2h2v2zm0-4h-2v-4h2v4z',
  compress: 'M8 19h3v3h2v-3h3l-4-4-4 4zm8-15h-3V1h-2v3H8l4 4 4-4zM4 9v2h16V9H4zm0 3h16v2H4z',
  refresh: 'M17.65 6.35C16.2 4.9 14.21 4 12 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08c-.82 2.33-3.04 4-5.65 4-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z',
};

class Place extends Directive {
  render(_props: Record<string, string>) {
    return nothing;
  }
  update(part: ElementPart, [props]: [Record<string, string>]) {
    const style = (part.element as HTMLElement).style;
    for (const [k, v] of Object.entries(props)) style.setProperty(k, v);
    return nothing;
  }
}

const place = directive(Place);

const ic = (name: string) => svg`<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d=${P[name]} /></svg>`;

const EXT: Record<string, string> = {};
for (const [kind, list] of Object.entries({
  image: 'jpg jpeg png gif webp heic heif avif bmp tif tiff svg raw cr2 nef arw dng',
  video: 'mp4 mov mkv avi webm m4v wmv flv mpg mpeg 3gp',
  audio: 'mp3 wav flac aac ogg opus m4a wma aiff',
  pdf: 'pdf',
  archive: 'zip tar gz tgz bz2 xz 7z rar zst iso dmg',
  code: 'js ts tsx jsx rs py go java c h cpp hpp cs rb php sh json yaml yml toml xml html css sql md',
})) {
  for (const e of list.split(' ')) EXT[e] = kind;
}

function fileKind(item: Pick<Item, 'kind' | 'name'>): string {
  if (item.kind === 'folder') return 'folder';
  const dot = item.name.lastIndexOf('.');
  return (dot > 0 && EXT[item.name.slice(dot + 1).toLowerCase()]) || 'doc';
}

const KIND_ICON: Record<string, string> = {
  folder: 'folder', image: 'image', video: 'video', audio: 'audio', pdf: 'doc', archive: 'archive', code: 'code', doc: 'doc',
};

const KIND_LABEL: Record<string, string> = {
  folder: 'Folder', image: 'Image', video: 'Video', audio: 'Audio', pdf: 'PDF', archive: 'Archive', code: 'Code', doc: 'File',
};

function itemIcon(item: Pick<Item, 'kind' | 'name'>): TemplateResult {
  const kind = fileKind(item);
  return html`<span class="ficon c-${kind}">${ic(KIND_ICON[kind])}</span>`;
}

// What the server can draw a thumbnail for.
const HAS_THUMB = /\.(jpe?g|png|gif|webp|hei[cf]|avif|tiff?|pdf|mp4|m4v|mov|webm|mkv|avi|mpe?g|wmv|flv|3gp)$/i;

const ACTIVITY: Record<string, (what: string, e: ActivityEntry) => string> = {
  'admin.access': (w) => `opened ${w} as an admin`,
  'file.upload': (w) => `uploaded ${w}`,
  'file.replace': (w) => `uploaded a new version of ${w}`,
  'file.preview': (w) => `opened ${w}`,
  'file.download': (w) => `downloaded ${w}`,
  'file.shrink': (w) => `asked to shrink ${w}`,
  'file.restore_version': (w) => `restored an earlier version of ${w}`,
  'file.restore_original': (w) => `restored the original of ${w}`,
  'shrink.done': (w) => `shrank ${w}`,
  'shrink.kept': (w) => `kept ${w} at its size`,
  'shrink.cancelled': (w) => `stopped shrinking ${w}`,
  'job.cancel': (w) => `cancelled shrinking ${w}`,
  'job.retry': (w) => `retried shrinking ${w}`,
  'folder.create': (w) => `created ${w}`,
  'item.rename': (w, e) => `renamed ${w} from “${e.old_name}”`,
  'item.move': (w) => `moved ${w}`,
  'item.trash': (w) => `moved ${w} to the trash`,
  'item.restore': (w) => `restored ${w} from the trash`,
  'share.grant': (w, e) => `shared ${w} with ${e.shared_with}`,
  'share.revoke': (w, e) => `stopped sharing ${w} with ${e.shared_with}`,
  'link.request': (w) => `requested a link to ${w}`,
  'link.update': (w) => `changed a link to ${w}`,
  'link.approve': (w) => `approved a link to ${w}`,
  'link.reject': (w) => `rejected a link to ${w}`,
  'link.revoke': (w) => `turned off a link to ${w}`,
  'link.view': (w) => `visited the link to ${w}`,
  'link.preview': (w) => `opened ${w}`,
  'link.download': (w) => `downloaded ${w}`,
};

const SHORTCUTS: [string, string][] = [
  ['/', 'Search'], ['Arrow keys', 'Move between items'], ['Enter', 'Open'], ['S', 'Add or remove a star'],
  ['I', 'Show or hide details'], ['F2', 'Rename'], ['Delete', 'Move to trash'], ['N', 'New folder'], ['U', 'Upload files'],
  ['← →', 'Previous or next file in a preview'], ['Esc', 'Close'], ['?', 'Show this list'],
];

function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB', 'TB', 'PB'];
  let v = n / 1024;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[u]}`;
}

const dateFmt = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
const timeFmt = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
const date = (s: string) => dateFmt.format(new Date(s));
const dateTime = (s: string) => timeFmt.format(new Date(s));

function ago(s: string | null): string {
  if (!s) return 'Never';
  const sec = (Date.now() - new Date(s).getTime()) / 1000;
  if (sec < 60) return 'Just now';
  if (sec < 3600) return `${Math.floor(sec / 60)} min ago`;
  if (sec < 86400) return `${Math.floor(sec / 3600)} h ago`;
  if (sec < 86400 * 7) return `${Math.floor(sec / 86400)} d ago`;
  return date(s);
}

function initials(name: string): string {
  const parts = name.trim().split(/\s+/);
  return ((parts[0]?.[0] ?? '') + (parts.length > 1 ? parts[parts.length - 1][0] : '')) || '?';
}

function device(ua: string | null): string {
  if (!ua) return 'Unknown device';
  // Programs that open the network drive start with their own name.
  if (!ua.startsWith('Mozilla/')) return ua.split(/[/ ]/)[0];
  const browser = /Edg\//.test(ua) ? 'Edge' : /Firefox\//.test(ua) ? 'Firefox' : /Chrome\//.test(ua) ? 'Chrome' : /Safari\//.test(ua) ? 'Safari' : 'Browser';
  const os = /Windows/.test(ua) ? 'Windows' : /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Mac OS X/.test(ua) ? 'macOS' : /Linux/.test(ua) ? 'Linux' : 'Unknown OS';
  return `${browser} on ${os}`;
}

function randomPassword(): string {
  const alphabet = 'abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789';
  const out: string[] = [];
  const buf = new Uint32Array(16);
  crypto.getRandomValues(buf);
  for (const v of buf) out.push(alphabet[v % alphabet.length]);
  return `${out.slice(0, 4).join('')}-${out.slice(4, 8).join('')}-${out.slice(8, 12).join('')}-${out.slice(12).join('')}`;
}

const ROLE_LABEL: Record<Role, string> = { admin: 'Admin', user: 'User', readonly: 'Read-only' };
const ACCESS_LABEL: Record<LinkAccess, string> = { view: 'View only', download: 'Download', edit: 'Edit', file_drop: 'File drop' };
const ACCESS_HELP: Record<LinkAccess, string> = {
  view: 'Visitors can open files in the browser and get no download button. Someone determined can still save what they see.',
  download: 'Visitors can open and download files. With a download limit they can only download.',
  edit: 'Visitors can download, upload, rename and delete inside the folder.',
  file_drop: 'Visitors can only upload. They cannot see what is in the folder.',
};
const STATUS_TAG: Record<LinkView['status'], string> = {
  pending: 'warn', active: 'ok', rejected: 'err', revoked: '', expired: '', exhausted: '',
};
const linkUrl = (token: string) => `${location.origin}/s/${token}`;

const LEVELS: Level[] = ['low', 'medium', 'high', 'extra'];
const LEVEL_LABEL: Record<Level, string> = { low: 'Low', medium: 'Medium', high: 'High', extra: 'Extra' };
// minifold keeps PNG lossless through Medium; photos, videos and PDFs lose a little quality from Medium up.
const LOSSY_FROM_MEDIUM = /\.(jpe?g|webp|gif|heic|heif|avif|pdf|mp4|m4v|mov|mkv|webm)$/i;
const LOSSY_FROM_HIGH = /\.png$/i;
const lossy = (level: Level, name: string) =>
  level !== 'low' && (LOSSY_FROM_MEDIUM.test(name) || (level !== 'medium' && LOSSY_FROM_HIGH.test(name)));
const levelHint = (level: Level, names: string[]) => {
  if (!names.length) {
    return level === 'low' ? 'Low keeps full quality for most files.'
      : `${LEVEL_LABEL[level]} lowers the quality of photos, videos and PDFs a little to save more space.`;
  }
  const n = names.filter((name) => lossy(level, name)).length;
  const what = names.length === 1 ? 'this file' : `${n} of the ${names.length} files`;
  if (n) return `${LEVEL_LABEL[level]} is lossy for ${what}: quality drops a little to save more space.`;
  return `${LEVEL_LABEL[level]} keeps full quality for ${names.length === 1 ? 'this file' : 'these files'}.`;
};
const JOB_TAG: Record<JobStatus, string> = {
  queued: 'Waiting', running: 'Shrinking', done: 'Shrunk', no_gain: 'Kept', failed: 'Failed', cancelled: 'Cancelled',
};
const saved = (from: number, to: number) => (from ? Math.round((1 - to / from) * 100) : 0);

/** A date input value (local day) as the end of that day. */
function endOfDay(day: string): string {
  const d = new Date(`${day}T23:59:59`);
  return d.toISOString();
}

function dayInput(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function wave(key: number, fraction: number): TemplateResult {
  const w = 300;
  const x = Math.max(0, Math.min(1, fraction)) * w;
  const d = 'M-24 7 q6 -5 12 0' + ' t12 0'.repeat(30);
  return html`<svg class="wave" viewBox="0 0 ${w} 14" preserveAspectRatio="none" aria-hidden="true">
    ${svg`<defs><clipPath id="wc${key}"><rect x="0" y="0" width=${x} height="14" /></clipPath></defs>
    ${x < w - 6 ? svg`<line class="track" x1=${Math.min(w - 2, x + 8)} y1="7" x2=${w - 2} y2="7" />` : nothing}
    <g clip-path="url(#wc${key})"><path class="ind" d=${d} /></g>`}
  </svg>`;
}

type View =
  | { name: 'boot' }
  | { name: 'setup' }
  | { name: 'login' }
  | { name: 'password' }
  | { name: 'drive'; folder: string | null; owner: string | null }
  | { name: 'search'; q: string }
  | { name: 'recent' }
  | { name: 'starred' }
  | { name: 'trash' }
  | { name: 'shared' }
  | { name: 'link'; token: string; folder: string | null }
  | { name: 'admin'; tab: AdminTab };

type AdminTab = 'overview' | 'users' | 'access' | 'links' | 'jobs' | 'audit' | 'settings';
type LinkTab = 'pending' | 'active' | 'history';

function parseRoute(): View {
  const path = location.pathname;
  const q = new URLSearchParams(location.search);
  const link = path.match(/^\/s\/([A-Za-z0-9_-]+)$/);
  if (link) return { name: 'link', token: link[1], folder: q.get('f') };
  if (path === '/search') return { name: 'search', q: q.get('q') ?? '' };
  if (path === '/recent') return { name: 'recent' };
  if (path === '/starred') return { name: 'starred' };
  if (path === '/trash') return { name: 'trash' };
  if (path === '/shared') return { name: 'shared' };
  if (path === '/admin') return { name: 'admin', tab: 'overview' };
  const admin = path.match(/^\/admin\/(users|access|links|jobs|audit|settings)$/);
  if (admin) return { name: 'admin', tab: admin[1] as AdminTab };
  const folder = path.match(/^\/drive\/([0-9a-f-]{36})$/);
  if (folder) return { name: 'drive', folder: folder[1], owner: null };
  return { name: 'drive', folder: null, owner: q.get('owner') };
}

class DrivikApp extends LitElement {
  private me: User | null = null;
  private view: View = { name: 'boot' };
  private loading = false;
  private pageError = '';

  private listing: Listing | null = null;
  private trashItems: Item[] = [];
  private sharedItems: SharedItem[] = [];
  private sharedUnseen = 0;
  private access: AccessRow[] = [];
  private adminLinks: LinkView[] = [];
  private linkTab: LinkTab = 'pending';
  private linkInfo: LinkInfo | null = null;
  private linkToken = '';
  private linkListing: PublicListing | null = null;
  private results: Item[] = [];
  private selected: Item | null = null;
  private stars = new Set<string>();
  private viewer: Viewer | null = null;
  private activity: { id: string; entries: ActivityEntry[] | null; error: string } | null = null;
  private showDetails = localStorage.getItem('drivik.details') === '1';
  private layout: 'grid' | 'list' = localStorage.getItem('drivik.layout') === 'list' ? 'list' : 'grid';
  private dragging = false;

  private shrinkOptions: ShrinkOptions | null = null;
  private uploadShrink = (localStorage.getItem('drivik.shrink') ?? '') as Level | '';
  /** Old versions of the selected file. A new `updated_at` loads them again. */
  private versions: { id: string; at: string; list: FileVersion[] | null; error: string } | null = null;
  private shrinkInfo: { id: string; state: ShrinkState } | null = null;
  private shrinkFetching = '';
  private shrinkTimer = 0;
  private jobs: JobView[] = [];
  private jobTab: 'active' | 'history' = 'active';
  private overview: Overview | null = null;
  private users: UserRow[] = [];
  private settings: Settings | null = null;
  private audit: AuditRow[] = [];
  private auditMore = false;
  private auditFilter: AuditFilter = { actor: '', action: '', result: '', from: '', to: '' };

  private dialog: (() => TemplateResult) | null = null;
  private dialogError = '';
  private busy = false;
  private menu: { x: number; y: number; body: () => TemplateResult } | null = null;
  private fabOpen = false;
  private snacks: Snack[] = [];
  private uploads: Upload[] = [];
  private uploading = false;
  private seq = 0;

  createRenderRoot() {
    return this;
  }

  connectedCallback() {
    super.connectedCallback();
    this.applyTheme();
    window.addEventListener('popstate', () => (this.viewer ? this.hidePreview() : this.route()));
    window.addEventListener('keydown', (e) => this.keyPressed(e));
    window.addEventListener('beforeunload', (e) => {
      if (this.uploading) e.preventDefault();
    });
    this.boot();
  }

  private r() {
    this.requestUpdate();
  }

  private applyTheme() {
    const saved = localStorage.getItem('drivik.theme');
    const dark = saved ? saved === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
    document.documentElement.classList.toggle('dark', dark);
  }

  private toggleTheme() {
    const dark = !document.documentElement.classList.contains('dark');
    localStorage.setItem('drivik.theme', dark ? 'dark' : 'light');
    this.applyTheme();
    this.closeLayers();
  }

  private async boot() {
    if (parseRoute().name === 'link') return this.route();
    try {
      const setup = await api<{ needed: boolean }>('GET', '/setup');
      if (setup.needed) {
        this.view = { name: 'setup' };
        return this.r();
      }
      this.me = await api<User>('GET', '/me');
      this.afterLogin();
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) {
        this.view = { name: 'login' };
        this.r();
        return;
      }
      this.view = { name: 'login' };
      this.toast(this.message(e), true);
    }
  }

  private afterLogin() {
    if (!this.me) throw new Error('not signed in');
    if (this.me.must_change_password) {
      this.view = { name: 'password' };
      return this.r();
    }
    if (this.me.role !== 'readonly') {
      api<ShrinkOptions>('GET', '/shrink/options')
        .then((o) => {
          this.shrinkOptions = o;
          this.r();
        })
        .catch(() => {});
    }
    api<Item[]>('GET', '/starred')
      .then((items) => {
        this.stars = new Set(items.map((i) => i.id));
        this.r();
      })
      .catch(() => {});
    const home = this.me.role === 'readonly' ? '/shared' : '/drive';
    if (location.pathname === '/' || location.pathname === '/login') history.replaceState(null, '', home);
    this.route();
  }

  private go(url: string) {
    if (location.pathname + location.search !== url) history.pushState(null, '', url);
    this.route();
  }

  private nav = (e: Event) => {
    const a = e.currentTarget as HTMLAnchorElement;
    const ev = e as MouseEvent;
    if (ev.ctrlKey || ev.metaKey || ev.shiftKey || ev.button !== 0) return;
    e.preventDefault();
    this.go(a.getAttribute('href') ?? '/drive');
  };

  private route() {
    let view = parseRoute();
    if (view.name !== 'link' && !this.me) return;
    if (view.name === 'admin' && this.me?.role !== 'admin') {
      history.replaceState(null, '', '/drive');
      view = { name: 'drive', folder: null, owner: null };
    }
    this.view = view;
    this.listing = null;
    this.results = [];
    this.viewer = null;
    this.closeLayers();
    this.selected = null;
    this.pageError = '';
    this.load();
    if (this.me && view.name !== 'shared') this.loadUnseen();
  }

  private async loadUnseen() {
    try {
      this.sharedUnseen = (await api<{ count: number }>('GET', '/shared/unseen')).count;
      this.r();
    } catch {
      // The badge is a hint; the page itself reports real errors.
    }
  }

  private async load() {
    const v = this.view;
    // A slower response for a view the user already left must not overwrite the new one.
    const current = () => this.view === v;
    this.loading = true;
    this.activity = null;
    this.r();
    try {
      if (v.name === 'drive') {
        const qs = v.owner ? `?owner=${encodeURIComponent(v.owner)}` : '';
        const listing = await api<Listing>('GET', `/folders/${v.folder ?? 'root'}/children${qs}`);
        if (current()) this.listing = listing;
      } else if (v.name === 'trash') {
        const items = await api<Item[]>('GET', '/trash');
        if (current()) this.trashItems = items;
      } else if (v.name === 'shared') {
        const items = await api<SharedItem[]>('GET', '/shared');
        if (current()) {
          this.sharedItems = items;
          this.sharedUnseen = 0;
        }
      } else if (v.name === 'link') {
        const base = `/s/${v.token}`;
        // Fetched once per link, so moving between folders is not logged as another visit.
        const info = this.linkInfo && this.linkToken === v.token ? this.linkInfo : await api<LinkInfo>('GET', base);
        const browsable = info.kind === 'folder' && info.access !== 'file_drop';
        const listing = browsable ? await api<PublicListing>('GET', `${base}/folders/${v.folder ?? info.item_id}/children`) : null;
        if (current()) {
          this.linkInfo = info;
          this.linkToken = v.token;
          this.linkListing = listing;
        }
      } else if (v.name === 'search') {
        const results = await api<Item[]>('GET', `/search?q=${encodeURIComponent(v.q)}`);
        if (current()) this.results = results;
      } else if (v.name === 'recent' || v.name === 'starred') {
        const results = await api<Item[]>('GET', `/${v.name}`);
        if (current()) this.results = results;
      } else if (v.name === 'admin') {
        if (v.tab === 'overview') {
          const overview = await api<Overview>('GET', '/admin/overview');
          if (current()) this.overview = overview;
        }
        if (v.tab === 'users') {
          const users = await api<UserRow[]>('GET', '/admin/users');
          if (current()) this.users = users;
        }
        if (v.tab === 'settings') {
          const settings = await api<Settings>('GET', '/admin/settings');
          if (current()) this.settings = settings;
        }
        if (v.tab === 'access') {
          const access = await api<AccessRow[]>('GET', '/admin/access');
          if (current()) this.access = access;
        }
        if (v.tab === 'links') {
          const links = await api<LinkView[]>('GET', `/admin/links?state=${this.linkTab}`);
          if (current()) this.adminLinks = links;
        }
        if (v.tab === 'jobs') {
          const jobs = await api<JobView[]>('GET', `/admin/jobs?state=${this.jobTab}`);
          if (current()) {
            this.jobs = jobs;
            // Running jobs report progress, so keep the active list fresh while it is open.
            if (this.jobTab === 'active' && jobs.length) setTimeout(() => current() && this.load(), 3000);
          }
        }
        if (v.tab === 'audit') await this.loadAudit(false);
      }
    } catch (e) {
      if (this.handleAuth(e)) return;
      if (current()) this.pageError = this.message(e);
    } finally {
      if (current()) this.loading = false;
      this.r();
    }
  }

  private handleAuth(e: unknown): boolean {
    if (e instanceof ApiError && e.status === 401 && this.view.name !== 'login' && this.view.name !== 'link') {
      this.me = null;
      this.view = { name: 'login' };
      this.viewer = null;
      this.closeLayers();
      this.toast('Your session ended. Sign in again.', true);
      return true;
    }
    return false;
  }

  private message(e: unknown): string {
    if (e instanceof ApiError) return e.message;
    if (e instanceof TypeError) return 'Cannot reach the server.';
    return String(e);
  }

  private toast(text: string, error = false, action?: Snack['action']) {
    const key = ++this.seq;
    this.snacks = [...this.snacks, { key, text, error, action }];
    this.r();
    setTimeout(() => {
      this.snacks = this.snacks.filter((s) => s.key !== key);
      this.r();
    }, action ? 8000 : 5000);
  }

  private closeLayers() {
    this.dialog = null;
    this.dialogError = '';
    this.busy = false;
    this.menu = null;
    this.fabOpen = false;
    this.r();
  }

  private openDialog(body: () => TemplateResult) {
    this.menu = null;
    this.fabOpen = false;
    this.dialogError = '';
    this.busy = false;
    this.dialog = body;
    this.r();
    this.updateComplete.then(() => {
      const first = this.querySelector<HTMLElement>('.dialog [autofocus], .dialog input, .dialog button');
      first?.focus();
    });
  }

  private async act(work: () => Promise<void>) {
    if (this.busy) return;
    this.busy = true;
    this.dialogError = '';
    this.r();
    try {
      await work();
    } catch (e) {
      if (this.handleAuth(e)) return;
      const inline = this.dialog || ['setup', 'login', 'password', 'link'].includes(this.view.name);
      if (inline) this.dialogError = this.message(e);
      else this.toast(this.message(e), true);
    } finally {
      this.busy = false;
      this.r();
    }
  }

  private openMenu(e: Event, body: () => TemplateResult) {
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    const x = Math.min(rect.left, window.innerWidth - 240);
    const y = rect.bottom + 4 + 320 > window.innerHeight ? Math.max(8, rect.top - 320) : rect.bottom + 4;
    this.fabOpen = false;
    this.menu = { x, y, body };
    this.r();
  }

  private form(e: Event): Record<string, string> {
    e.preventDefault();
    const data = new FormData(e.target as HTMLFormElement);
    const out: Record<string, string> = {};
    data.forEach((v, k) => (out[k] = String(v)));
    return out;
  }

  // Auth screens

  private renderSetup() {
    const submit = (e: Event) => {
      const f = this.form(e);
      if (f.password !== f.confirm) {
        this.dialogError = 'The passwords do not match.';
        return this.r();
      }
      this.act(async () => {
        await api('POST', '/setup', {
          code: f.code.trim(),
          username: f.username.trim(),
          display_name: f.display_name.trim(),
          password: f.password,
        });
        this.view = { name: 'login' };
        this.dialogError = '';
        this.toast('Admin account created. Sign in to continue.');
      });
    };
    return html`<div class="center-page">
      <form class="login" @submit=${submit}>
        <div class="shape-hero">${ic('shield')}</div>
        <h1>Set up Drivik</h1>
        <p class="lead muted">Create the first admin account. The setup code is printed in the server log.</p>
        <div class="field"><label for="code">Setup code</label>
          <input class="input" id="code" name="code" required autocomplete="off" placeholder="XXXX-XXXX-XXXX-XXXX" /></div>
        <div class="field"><label for="dn">Display name</label>
          <input class="input" id="dn" name="display_name" required maxlength="64" /></div>
        <div class="field"><label for="un">Username</label>
          <input class="input" id="un" name="username" required minlength="3" maxlength="32" pattern="[a-z0-9._\\-]+"
            autocomplete="username" title="3 to 32 characters: a-z, 0-9, dot, dash, underscore" /></div>
        <div class="field"><label for="pw">Password</label>
          <input class="input" id="pw" name="password" type="password" required minlength="12" autocomplete="new-password" /></div>
        <div class="field"><label for="pw2">Confirm password</label>
          <input class="input" id="pw2" name="confirm" type="password" required minlength="12" autocomplete="new-password" /></div>
        <p class="muted small">At least 12 characters. A long passphrase works well.</p>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="form-actions"><span></span>
          <button class="btn filled lg" ?disabled=${this.busy}>Create admin</button></div>
      </form>
    </div>`;
  }

  private renderLogin() {
    const submit = (e: Event) => {
      const f = this.form(e);
      this.act(async () => {
        this.me = await api<User>('POST', '/auth/login', { username: f.username.trim(), password: f.password });
        this.dialogError = '';
        this.afterLogin();
      });
    };
    return html`<div class="center-page">
      <form class="login" @submit=${submit}>
        <div class="shape-hero">${ic('lock')}</div>
        <h1>Sign in to Drivik</h1>
        <p class="lead muted">Your files stay on this server.</p>
        <div class="field"><label for="un">Username</label>
          <input class="input" id="un" name="username" required autocomplete="username" autofocus /></div>
        <div class="field"><label for="pw">Password</label>
          <input class="input" id="pw" name="password" type="password" required autocomplete="current-password" /></div>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="form-actions"><span class="muted small">Forgot it? Ask your admin.</span>
          <button class="btn filled lg" ?disabled=${this.busy}>Sign in</button></div>
      </form>
    </div>`;
  }

  private passwordForm(onDone: () => void, inDialog: boolean) {
    const submit = (e: Event) => {
      const f = this.form(e);
      if (f.new !== f.confirm) {
        this.dialogError = 'The new passwords do not match.';
        return this.r();
      }
      this.act(async () => {
        this.me = await api<User>('POST', '/auth/password', { current: f.current, new: f.new });
        onDone();
      });
    };
    return html`<form @submit=${submit}>
      <div class="field"><label for="cur">${inDialog ? 'Current password' : 'Temporary password'}</label>
        <input class="input" id="cur" name="current" type="password" required autocomplete="current-password" /></div>
      <div class="field"><label for="np">New password</label>
        <input class="input" id="np" name="new" type="password" required minlength="12" autocomplete="new-password" /></div>
      <div class="field"><label for="np2">Confirm new password</label>
        <input class="input" id="np2" name="confirm" type="password" required minlength="12" autocomplete="new-password" /></div>
      <p class="muted small">At least 12 characters. Other signed-in devices are signed out, and app passwords stop working.</p>
      ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
      <div class=${inDialog ? 'actions' : 'form-actions'}>
        ${inDialog
          ? html`<button type="button" class="btn text" @click=${() => this.closeLayers()}>Cancel</button>`
          : html`<button type="button" class="btn text" @click=${() => this.logout()}>Sign out</button>`}
        <button class="btn filled ${inDialog ? '' : 'lg'}" ?disabled=${this.busy}>Change password</button>
      </div>
    </form>`;
  }

  private renderForcedPassword() {
    return html`<div class="center-page">
      <div class="login">
        <div class="shape-hero">${ic('key')}</div>
        <h1>Choose a new password</h1>
        <p class="lead muted">Your admin gave you a temporary password. Set your own to continue.</p>
        ${this.passwordForm(() => {
          this.dialogError = '';
          this.toast('Password changed.');
          this.afterLogin();
        }, false)}
      </div>
    </div>`;
  }

  private async logout() {
    try {
      await api('POST', '/auth/logout');
    } catch (e) {
      if (!(e instanceof ApiError && e.status === 401)) {
        this.toast(this.message(e), true);
        return;
      }
    }
    this.me = null;
    this.listing = null;
    this.view = { name: 'login' };
    history.replaceState(null, '', '/');
    this.closeLayers();
  }

  // Shell

  render() {
    const v = this.view;
    if (v.name === 'boot') return html`<div class="center-page"></div>${this.renderSnacks()}`;
    if (v.name === 'setup') return html`${this.renderSetup()}${this.renderSnacks()}`;
    if (v.name === 'login') return html`${this.renderLogin()}${this.renderSnacks()}`;
    if (v.name === 'password') return html`${this.renderForcedPassword()}${this.renderSnacks()}`;
    if (v.name === 'link') return this.renderLinkPage(v.token, v.folder);
    const me = this.me!;
    const canAdd = v.name === 'drive' && !!this.listing?.can_write;
    const railLink = (href: string, icon: string, label: string, on: boolean) =>
      html`<a href=${href} class=${on ? 'on' : ''} @click=${this.nav} aria-current=${on ? 'page' : 'false'}>
        <span class="pill">${ic(icon)}</span>${label}</a>`;
    return html`<div class="app" ?inert=${!!this.viewer} @click=${() => (this.menu || this.fabOpen) && this.closeLayers()}>
        <nav class="rail" aria-label="Main">
          ${canAdd
            ? html`<button class="fab" aria-label="New" title="New" @click=${(e: Event) => {
                e.stopPropagation();
                this.menu = null;
                this.fabOpen = !this.fabOpen;
                this.r();
              }}>${ic('add')}</button>`
            : html`<div class="fab-space"></div>`}
          ${me.role !== 'readonly' ? railLink('/drive', 'home', 'My Drive', (v.name === 'drive' && this.listing?.owner.id === me.id) || v.name === 'search') : nothing}
          ${railLink('/recent', 'clock', 'Recent', v.name === 'recent')}
          ${railLink('/starred', 'star', 'Starred', v.name === 'starred')}
          <a href="/shared" class=${v.name === 'shared' || (v.name === 'drive' && !!this.listing && this.listing.owner.id !== me.id && !this.listing.admin_view) ? 'on' : ''}
            @click=${this.nav} aria-current=${v.name === 'shared' ? 'page' : 'false'}>
            <span class="pill">${ic('shared')}${this.sharedUnseen
              ? html`<span class="badge" aria-label="${this.sharedUnseen} new">${this.sharedUnseen > 99 ? '99+' : this.sharedUnseen}</span>`
              : nothing}</span>Shared</a>
          ${me.role !== 'readonly' ? railLink('/trash', 'trash', 'Trash', v.name === 'trash') : nothing}
          ${me.role === 'admin' ? railLink('/admin', 'shield', 'Admin', v.name === 'admin') : nothing}
          <div class="sep"></div>
        </nav>
        <div class="main">
          <header class="topbar">
            <a class="logo" href="/drive" @click=${this.nav}><span class="mark"></span><span>Drivik</span></a>
            <form class="search" role="search" @submit=${(e: Event) => {
              const q = this.form(e).q.trim();
              if (q) this.go(`/search?q=${encodeURIComponent(q)}`);
            }}>
              ${ic('search')}
              <input name="q" placeholder="Search files" aria-label="Search files"
                .value=${v.name === 'search' ? v.q : ''} />
            </form>
            <div class="grow"></div>
            <button class="icon-btn" title="Theme" aria-label="Toggle dark mode" @click=${() => this.toggleTheme()}>${ic('dark')}</button>
            <button class="avatar" title=${me.display_name} aria-label="Account" @click=${(e: Event) => this.openMenu(e, () => this.accountMenu())}>
              ${initials(me.display_name)}</button>
          </header>
          <div class="content">${this.renderPage()}</div>
        </div>
      </div>
      ${this.renderViewer()}
      ${this.fabOpen ? this.renderFabMenu() : nothing}
      ${this.menu
        ? html`<div class="menu" role="menu" ${place({ left: `${this.menu.x}px`, top: `${this.menu.y}px` })}
            @click=${(e: Event) => e.stopPropagation()}>${this.menu.body()}</div>`
        : nothing}
      ${this.dialog
        ? html`<div class="scrim" @click=${(e: Event) => e.target === e.currentTarget && this.closeLayers()}>
            <div class="dialog" role="dialog" aria-modal="true">${this.dialog()}</div></div>`
        : nothing}
      ${this.renderUploads()} ${this.renderSnacks()}
      <input type="file" id="pick-files" multiple hidden @change=${(e: Event) => this.picked(e, false)} />
      <input type="file" id="pick-folder" webkitdirectory hidden @change=${(e: Event) => this.picked(e, true)} />`;
  }

  private accountMenu() {
    const me = this.me!;
    return html`<div class="label"><b>${me.display_name}</b><br />${me.username} · ${ROLE_LABEL[me.role]}</div>
      <hr />
      <button role="menuitem" @click=${() => this.openSessions()}>${ic('devices')} Signed-in devices</button>
      <button role="menuitem" @click=${() => this.appPasswords()}>${ic('storage')} App passwords</button>
      <button role="menuitem" @click=${() => this.openDialog(() => html`<h2>Change password</h2>${this.passwordForm(() => {
        this.closeLayers();
        this.toast('Password changed. Other devices were signed out, and app passwords no longer work.');
      }, true)}`)}>${ic('key')} Change password</button>
      <button role="menuitem" @click=${() => this.toggleTheme()}>${ic('dark')} Toggle dark mode</button>
      <button role="menuitem" @click=${() => this.shortcutsDialog()}>${ic('info')} Keyboard shortcuts</button>
      <hr />
      <button role="menuitem" @click=${() => this.logout()}>${ic('logout')} Sign out</button>`;
  }

  private renderFabMenu() {
    return html`<div class="fabmenu" @click=${(e: Event) => e.stopPropagation()}>
      <button @click=${() => this.newFolder()}>${ic('newfolder')} New folder</button>
      <button @click=${() => this.pick('pick-files')}>${ic('upload')} Upload files</button>
      <button @click=${() => this.pick('pick-folder')}>${ic('folder')} Upload folder</button>
      ${this.shrinkPicker()}
    </div>`;
  }

  private renderSnacks() {
    return html`<div class="snacks" aria-live="polite">
      ${this.snacks.map(
        (s) => html`<div class="snack ${s.error ? 'err' : ''}">${s.text}
          ${s.action
            ? html`<button class="btn text" @click=${() => {
                s.action!.run();
                this.snacks = this.snacks.filter((x) => x.key !== s.key);
                this.r();
              }}>${s.action.label}</button>`
            : nothing}</div>`,
      )}
    </div>`;
  }

  private renderPage() {
    const v = this.view;
    if (v.name === 'drive') return this.renderDrive();
    if (v.name === 'search') {
      return this.renderHits(`Results for “${v.q}”`, 'search', 'No matches', 'Search looks at the names of your files and those shared with you.');
    }
    if (v.name === 'recent') return this.renderHits('Recent', 'clock', 'Nothing here yet', 'Files you open, download or upload appear here.');
    if (v.name === 'starred') return this.renderHits('Starred', 'star', 'No stars yet', 'Star a file or folder from its menu to find it here.');
    if (v.name === 'trash') return this.renderTrash();
    if (v.name === 'shared') return this.renderShared();
    if (v.name === 'admin') return this.renderAdmin(v.tab);
    return nothing;
  }

  private renderError() {
    return html`<div class="notice err">${ic('warn')}<div class="grow">${this.pageError}</div>
      <button class="btn text" @click=${() => this.load()}>Retry</button></div>`;
  }

  // Drive

  /** Signed in as someone who reaches this folder only because it was shared with them. */
  private viaShare(l: Listing | null): boolean {
    return !!l && l.owner.id !== this.me!.id && this.me!.role !== 'admin';
  }

  private driveRoot(): string {
    const l = this.listing;
    if (!l || l.owner.id === this.me!.id) return '/drive';
    if (this.viaShare(l)) return '/shared';
    return `/drive?owner=${l.owner.id}`;
  }

  private renderDrive() {
    const l = this.listing;
    const mine = !l || l.owner.id === this.me!.id;
    const rootName = mine ? 'My Drive' : this.viaShare(l) ? 'Shared with me' : `${l!.owner.display_name}'s drive`;
    const folders = l?.items.filter((i) => i.kind === 'folder') ?? [];
    const files = l?.items.filter((i) => i.kind === 'file') ?? [];
    const dropHandlers = l?.can_write
      ? {
          over: (e: DragEvent) => {
            if (!e.dataTransfer?.types.includes('Files')) return;
            e.preventDefault();
            if (!this.dragging) {
              this.dragging = true;
              this.r();
            }
          },
          leave: (e: DragEvent) => {
            if (e.currentTarget === e.target) {
              this.dragging = false;
              this.r();
            }
          },
          drop: (e: DragEvent) => this.dropped(e),
        }
      : null;
    return html`<section class="panel ${this.dragging ? 'drop' : ''}"
        @dragover=${dropHandlers?.over} @dragleave=${dropHandlers?.leave} @drop=${dropHandlers?.drop}>
        ${l?.admin_view
          ? html`<div class="notice info">${ic('eye')}<div>You are viewing <b>${l.owner.display_name}</b>'s drive as an admin.
              Every folder and file you open or download here is recorded in the audit log. Thumbnails are off.</div></div>`
          : nothing}
        <div class="head">
          <nav class="crumbs" aria-label="Folder path">
            <a href=${this.driveRoot()} @click=${this.nav}>${rootName}</a>
            ${l?.path.map((c) => html`${ic('chev')}<a href="/drive/${c.id}" @click=${this.nav}>${c.name}</a>`)}
          </nav>
          <div class="grow"></div>
          ${l?.folder && l.can_write
            ? html`<button class="btn tonal" @click=${() => this.shareDialog(l.folder!)}>${ic('share')} Share</button>`
            : nothing}
          ${this.layoutToggle()}
          <button class="icon-btn" title="Details" aria-label="Toggle details" aria-pressed=${this.showDetails}
            @click=${() => this.toggleDetails()}>${ic('info')}</button>
        </div>
        ${this.pageError ? this.renderError() : nothing}
        ${l && !l.can_write && !l.admin_view
          ? html`<div class="notice info">${ic('lock')}<div>You can browse and download here, but not add or change files.</div></div>`
          : nothing}
        ${l && l.items.length === 0 && !this.loading
          ? html`<div class="empty">
              <div class="shape-hero soft">${ic('folder')}</div>
              <h2>${l.folder ? 'This folder is empty' : `${mine ? 'Your drive' : rootName} is empty`}</h2>
              <p class="muted">${l.can_write ? 'Drop files here, or use the + button to upload or create a folder.' : 'Nothing here yet.'}</p>
              ${l.can_write ? html`<button class="btn filled" @click=${() => this.pick('pick-files')}>${ic('upload')} Upload files</button>` : nothing}
            </div>`
          : nothing}
        ${this.layout === 'grid' ? this.renderGrid(folders, files) : this.renderList([...folders, ...files], false)}
      </section>
      ${this.showDetails ? this.renderDetails() : nothing}`;
  }

  private layoutToggle() {
    const set = (layout: 'grid' | 'list') => {
      this.layout = layout;
      localStorage.setItem('drivik.layout', layout);
      this.r();
    };
    return html`<div class="group" role="group" aria-label="Layout">
      <button class=${this.layout === 'grid' ? 'on' : ''} aria-pressed=${this.layout === 'grid'} @click=${() => set('grid')} title="Grid">${ic('grid')}</button>
      <button class=${this.layout === 'list' ? 'on' : ''} aria-pressed=${this.layout === 'list'} @click=${() => set('list')} title="List">${ic('list')}</button>
    </div>`;
  }

  private toggleDetails() {
    this.showDetails = !this.showDetails;
    localStorage.setItem('drivik.details', this.showDetails ? '1' : '0');
    this.r();
  }

  private select(item: Item) {
    // Small screens have no details panel, so a tap opens the file.
    if (matchMedia('(max-width: 900px)').matches) return this.open(item);
    this.selected = this.selected?.id === item.id ? null : item;
    this.r();
  }

  private open(item: Item) {
    if (item.kind === 'folder') return this.go(`/drive/${item.id}`);
    const files = this.shown().filter((i) => i.kind === 'file');
    const at = files.findIndex((i) => i.id === item.id);
    if (at < 0) this.preview([item], 0);
    else this.preview(files, at);
  }

  /** The items on the current page, in order. */
  private shown(): Item[] {
    const v = this.view.name;
    return v === 'drive' ? this.listing?.items ?? [] : v === 'shared' ? this.sharedItems : this.results;
  }

  private thumb(item: Item) {
    const kind = fileKind(item);
    const drawn = item.kind === 'file' && HAS_THUMB.test(item.name) && !this.listing?.admin_view;
    // The icon stays underneath, for files that turn out to have no picture.
    return html`<div class="thumb t-${kind}">${ic(KIND_ICON[kind])}
      ${drawn
        ? keyed(item.id, html`<img loading="lazy" alt="" src="/api/v1/items/${item.id}/thumbnail?v=${Date.parse(item.updated_at)}" />`)
        : nothing}</div>`;
  }

  private starMark(item: Item) {
    return this.stars.has(item.id) ? html`<span class="star" title="Starred">${ic('star')}</span>` : nothing;
  }

  private async toggleStar(item: Item) {
    this.closeLayers();
    const on = !this.stars.has(item.id);
    try {
      await api(on ? 'PUT' : 'DELETE', `/items/${item.id}/star`);
      if (on) this.stars.add(item.id);
      else this.stars.delete(item.id);
      if (this.view.name === 'starred') await this.load();
      this.r();
    } catch (e) {
      if (!this.handleAuth(e)) this.toast(this.message(e), true);
    }
  }

  private moreButton(item: Item) {
    return html`<button class="icon-btn" aria-label="More actions for ${item.name}" title="More"
      @click=${(e: Event) => this.openMenu(e, () => this.itemMenu(item))}>${ic('more')}</button>`;
  }

  private renderGrid(folders: Item[], files: Item[]) {
    const sel = this.selected?.id;
    return html`
      ${folders.length
        ? html`<div class="section-label">Folders</div>
            <div class="grid">
              ${folders.map(
                (f) => html`<div class="folder ${sel === f.id ? 'sel' : ''}" tabindex="0" role="button" aria-label="Open folder ${f.name}"
                    data-item=${f.id} @click=${() => this.open(f)}>
                    ${itemIcon(f)}<span class="grow ellipsis" title=${f.name}>${f.name}</span>${this.starMark(f)}${this.moreButton(f)}
                  </div>`,
              )}
            </div>`
        : nothing}
      ${files.length
        ? html`<div class="section-label">Files</div>
            <div class="grid">
              ${files.map(
                (f) => html`<div class="card ${sel === f.id ? 'sel' : ''}" tabindex="0" role="button" aria-label=${f.name}
                    data-item=${f.id} @click=${() => this.select(f)} @dblclick=${() => this.open(f)}>
                    <div class="top">${itemIcon(f)}<span class="grow ellipsis" title=${f.name}>${f.name}</span>${this.starMark(f)}${this.moreButton(f)}</div>
                    ${this.thumb(f)}
                  </div>`,
              )}
            </div>`
        : nothing}`;
  }

  private renderList(items: Item[], withLocation: boolean) {
    if (!items.length) return nothing;
    const sel = this.selected?.id;
    return html`<div class="table-wrap"><table>
      <thead><tr><th>Name</th>${withLocation ? html`<th>Location</th>` : nothing}<th>Modified</th><th>Size</th><th></th></tr></thead>
      <tbody>
        ${items.map(
          (i) => html`<tr class="click ${sel === i.id ? 'sel' : ''}" tabindex="0" data-item=${i.id}
              @click=${() => (i.kind === 'folder' ? this.open(i) : this.select(i))} @dblclick=${() => i.kind === 'file' && this.open(i)}>
              <td class="wrap"><div class="namecell">${itemIcon(i)}<span>${i.name}</span>${this.starMark(i)}</div></td>
              ${withLocation ? html`<td class="muted">${i.parent_name ?? (i.owner_id === this.me!.id ? 'My Drive' : 'Shared with me')}</td>` : nothing}
              <td class="muted">${date(i.updated_at)}</td>
              <td class="muted">${i.kind === 'folder' ? '—' : bytes(i.size)}</td>
              <td>${this.moreButton(i)}</td>
            </tr>`,
        )}
      </tbody></table></div>`;
  }

  private renderDetails() {
    const item = this.selected ?? this.listing?.folder ?? null;
    return html`<aside class="side" aria-label="Details">
      <div class="head"><h2 class="grow">Details</h2>
        <button class="icon-btn" aria-label="Close details" @click=${() => this.toggleDetails()}>${ic('close')}</button></div>
      ${item
        ? html`${this.thumb(item)}
            <h3 class="detail-name">${item.name}</h3>
            <dl class="kv">
              <dt>Type</dt><dd>${KIND_LABEL[fileKind(item)]}</dd>
              ${item.kind === 'file' ? html`<dt>Size</dt><dd>${bytes(item.size)}</dd>` : nothing}
              <dt>Owner</dt><dd>${item.owner_name}</dd>
              <dt>Modified</dt><dd>${dateTime(item.updated_at)}</dd>
              <dt>Created</dt><dd>${dateTime(item.created_at)}</dd>
            </dl>
            ${item.kind === 'file'
              ? html`<div class="row"><button class="btn filled" @click=${() => this.open(item)}>${ic('eye')} Open</button>
                  <button class="btn tonal" @click=${() => this.download(item)}>${ic('download')} Download</button></div>`
              : nothing}
            ${this.renderShrink(item)}
            ${this.renderVersions(item)}
            ${this.renderActivity(item)}
            <div class="notice mt">${ic('lock')}
              <div class="small">Encrypted at rest on this server. Only people with access to this drive can open it.</div></div>`
        : html`<p class="muted">Select a file to see its details.</p>`}
    </aside>`;
  }

  private itemMenu(item: Item) {
    const v = this.view.name;
    const writable = this.canWrite(item);
    return html`
      <button role="menuitem" @click=${() => this.open(item)}>${ic(item.kind === 'folder' ? 'folder' : 'eye')} Open</button>
      ${item.kind === 'folder'
        ? nothing
        : html`<button role="menuitem" @click=${() => { this.closeLayers(); this.download(item); }}>${ic('download')} Download</button>`}
      <button role="menuitem" @click=${() => {
        this.selected = item;
        if (!this.showDetails) this.toggleDetails();
        this.closeLayers();
      }}>${ic('info')} Details</button>
      ${this.listing?.admin_view
        ? nothing
        : html`<button role="menuitem" @click=${() => this.toggleStar(item)}>${ic('star')} ${this.stars.has(item.id) ? 'Remove star' : 'Add star'}</button>`}
      ${writable
        ? html`<button role="menuitem" @click=${() => this.shareDialog(item)}>${ic('share')} Share</button>
            ${item.kind === 'file' && this.shrinkOptions?.enabled
              ? html`<button role="menuitem" @click=${() => this.shrinkDialog(item)}>${ic('compress')} Shrink…</button>`
              : nothing}
            <hr />
            <button role="menuitem" @click=${() => this.rename(item)}>${ic('edit')} Rename</button>
            ${v === 'shared' ? nothing : html`<button role="menuitem" @click=${() => this.move(item)}>${ic('move')} Move</button>`}
            <hr />
            <button role="menuitem" class="danger" @click=${() => this.trash(item)}>${ic('trash')} Move to trash</button>`
        : nothing}`;
  }

  private download(item: Item) {
    const a = document.createElement('a');
    a.href = `/api/v1/items/${item.id}/content`;
    a.download = item.name;
    document.body.append(a);
    a.click();
    a.remove();
  }

  private nameDialog(title: string, label: string, initial: string, action: string, save: (name: string) => Promise<void>) {
    this.openDialog(() => html`<h2>${title}</h2>
      <form @submit=${(e: Event) => {
        const name = this.form(e).name.trim();
        this.act(async () => {
          const shown = this.dialog;
          await save(name);
          if (this.dialog === shown) this.closeLayers();
        });
      }}>
        <div class="field"><label for="nm">${label}</label>
          <input class="input" id="nm" name="name" required maxlength="255" .value=${initial} autofocus
            @focus=${(e: FocusEvent) => {
              const input = e.target as HTMLInputElement;
              const dot = input.value.lastIndexOf('.');
              input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
            }} /></div>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions">
          <button type="button" class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
          <button class="btn filled" ?disabled=${this.busy}>${action}</button>
        </div>
      </form>`);
  }

  private newFolder() {
    const l = this.listing;
    if (!l) return;
    this.nameDialog('New folder', 'Folder name', 'Untitled folder', 'Create', async (name) => {
      await api('POST', '/folders', { parent_id: l.folder?.id ?? null, owner_id: l.owner.id, name });
      this.toast(`Created “${name}”.`);
      await this.load();
    });
  }

  private rename(item: Item) {
    this.nameDialog(`Rename ${item.kind}`, 'New name', item.name, 'Rename', async (name) => {
      await api('POST', `/items/${item.id}/rename`, { name });
      this.toast(`Renamed to “${name}”.`);
      await this.refreshSelected(item.id);
    });
  }

  private async trash(item: Item) {
    this.closeLayers();
    try {
      await api('POST', `/items/${item.id}/trash`);
      this.toast(`“${item.name}” moved to trash.`, false, {
        label: 'Undo',
        run: () => this.restore(item, false),
      });
      await this.load();
    } catch (e) {
      if (!this.handleAuth(e)) this.toast(this.message(e), true);
    }
  }

  private move(item: Item) {
    const ownerId = item.owner_id;
    const state = { listing: null as Listing | null, error: '' };
    const browse = async (folder: string | null) => {
      try {
        state.listing = await api<Listing>('GET', `/folders/${folder ?? 'root'}/children?owner=${ownerId}`);
        state.error = '';
      } catch (e) {
        state.error = this.message(e);
      }
      this.r();
    };
    const rootOk = ownerId === this.me!.id || this.me!.role === 'admin';
    const moveTo = async (here: string | null, confirm: boolean) => {
      try {
        await api('POST', `/items/${item.id}/move`, { parent_id: here, confirm });
      } catch (e) {
        if (e instanceof ApiError && e.code === 'SHARING_CHANGES') {
          this.confirm('Move out of the shared folder?', e.message, 'Move anyway', () => moveTo(here, true));
          return;
        }
        throw e;
      }
      this.closeLayers();
      this.toast(`Moved “${item.name}”.`);
      await this.load();
    };
    this.openDialog(() => {
      const l = state.listing;
      const here = l?.folder?.id ?? null;
      const folders = l?.items.filter((i) => i.kind === 'folder') ?? [];
      const blocked = here === item.parent_id || l?.path.some((c) => c.id === item.id) || here === item.id;
      return html`<h2>Move “${item.name}”</h2>
        <nav class="crumbs sm">
          ${rootOk
            ? html`<a href="#" @click=${(e: Event) => { e.preventDefault(); browse(null); }}>${ownerId === this.me!.id ? 'My Drive' : `${item.owner_name}'s drive`}</a>`
            : nothing}
          ${l?.path.map((c) => html`${ic('chev')}<a href="#" @click=${(e: Event) => { e.preventDefault(); browse(c.id); }}>${c.name}</a>`)}
        </nav>
        <div class="picker">
          ${state.error ? html`<p class="error-text">${state.error}</p>` : nothing}
          ${l && !folders.length ? html`<p class="muted">No folders here.</p>` : nothing}
          ${folders.map(
            (f) => html`<div class="folder" role="button" tabindex="0" aria-disabled=${f.id === item.id}
                @click=${() => f.id !== item.id && browse(f.id)}
                @keydown=${(e: KeyboardEvent) => e.key === 'Enter' && f.id !== item.id && browse(f.id)}>
                ${itemIcon(f)}<span class="grow ellipsis ${f.id === item.id ? 'muted' : ''}">${f.name}</span>${ic('chev')}</div>`,
          )}
        </div>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions">
          <button class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
          <button class="btn filled" ?disabled=${this.busy || !l || blocked || (!here && !rootOk)}
            @click=${() => this.act(() => moveTo(here, false))}>Move here</button>
        </div>`;
    });
    browse(rootOk ? null : item.parent_id);
  }

  // Sharing

  private renderShared() {
    const items = this.sharedItems;
    return html`<section class="panel">
      <div class="head"><h1 class="grow">Shared with me</h1></div>
      ${this.pageError ? this.renderError() : nothing}
      ${!this.loading && !items.length && !this.pageError
        ? html`<div class="empty"><div class="shape-hero soft">${ic('shared')}</div><h2>Nothing shared with you yet</h2>
            <p class="muted">Files and folders others share with you appear here.</p></div>`
        : nothing}
      ${items.length
        ? html`<div class="table-wrap"><table>
            <thead><tr><th>Name</th><th>Owner</th><th>Access</th><th>Shared</th><th></th></tr></thead>
            <tbody>${items.map(
              (i) => html`<tr class="click" tabindex="0" data-item=${i.id} @click=${() => this.open(i)}>
                <td class="wrap"><div class="namecell">${itemIcon(i)}<span>${i.name}</span>${this.starMark(i)}</div></td>
                <td class="muted">${i.owner_name}</td>
                <td><span class="tag ${i.role === 'editor' ? 'pri' : ''}">${i.role === 'editor' ? 'Editor' : 'Viewer'}</span></td>
                <td class="muted">${ago(i.shared_at)}${i.shared_by ? ` by ${i.shared_by}` : ''}</td>
                <td @click=${(e: Event) => e.stopPropagation()}>${this.moreButton(i)}</td>
              </tr>`,
            )}</tbody></table></div>`
        : nothing}
    </section>`;
  }

  private shareDialog(item: Pick<Item, 'id' | 'name' | 'kind' | 'owner_name'>) {
    const state = {
      shares: null as { owner_id: string; direct: Grant[]; inherited: Grant[] } | null,
      links: [] as LinkView[],
      error: '',
    };
    const load = async () => {
      try {
        [state.shares, state.links] = await Promise.all([
          api<{ owner_id: string; direct: Grant[]; inherited: Grant[] }>('GET', `/items/${item.id}/shares`),
          api<LinkView[]>('GET', `/items/${item.id}/links`),
        ]);
      } catch (e) {
        state.error = this.message(e);
      }
      this.r();
    };
    const grant = (userId: string, role: string) => api('PUT', `/items/${item.id}/shares/${userId}`, { role });
    const add = (e: Event) => {
      const f = this.form(e);
      this.act(async () => {
        const who = await api<{ id: string; display_name: string }>('GET', `/users/lookup?username=${encodeURIComponent(f.username.trim())}`);
        await grant(who.id, f.role);
        (e.target as HTMLFormElement).reset();
        this.toast(`Shared with ${who.display_name}.`);
        await load();
      });
    };
    const person = (g: Grant, editable: boolean) => html`<div class="setting">
      <span class="avatar sm">${initials(g.display_name)}</span>
      <div class="txt"><b>${g.display_name}</b>
        <span class="muted small">${g.username}${editable ? '' : ` · from ${g.from_name ? `“${g.from_name}”` : 'a folder above'}`}</span></div>
      ${editable
        ? html`<select class="input sm" aria-label="Access for ${g.display_name}" @change=${(e: Event) => this.act(async () => {
              await grant(g.user_id, (e.target as HTMLSelectElement).value);
              await load();
            })}>
              <option value="viewer" ?selected=${g.role === 'viewer'}>Viewer</option>
              <option value="editor" ?selected=${g.role === 'editor'}>Editor</option>
            </select>
            <button class="icon-btn" aria-label="Remove ${g.display_name}" title="Remove" @click=${() => this.act(async () => {
              await api('DELETE', `/items/${item.id}/shares/${g.user_id}`);
              await load();
            })}>${ic('close')}</button>`
        : html`<span class="tag">${g.role === 'editor' ? 'Editor' : 'Viewer'}</span>`}
    </div>`;
    this.openDialog(() => html`<h2>Share “${item.name}”</h2>
      <form class="row" @submit=${add}>
        <input class="input grow" name="username" required placeholder="Username" aria-label="Username to share with" autocomplete="off" />
        <select class="input sm" name="role" aria-label="Access"><option value="viewer">Viewer</option><option value="editor">Editor</option></select>
        <button class="btn filled" ?disabled=${this.busy}>Share</button>
      </form>
      <p class="muted small">Type the exact username. Viewers can open and download. Editors can also add, rename, move, delete and share.</p>
      ${state.error ? html`<p class="error-text">${state.error}</p>` : nothing}
      ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
      <h3 class="section-label">People with access</h3>
      <div class="setting"><span class="avatar sm">${initials(item.owner_name)}</span>
        <div class="txt"><b>${item.owner_name}</b></div><span class="tag pri">Owner</span></div>
      ${state.shares?.direct.map((g) => person(g, true))}
      ${state.shares?.inherited.map((g) => person(g, false))}
      <h3 class="section-label">Links</h3>
      ${state.links.length ? nothing : html`<p class="muted small">No links. Every link needs approval from an admin before it works.</p>`}
      ${state.links.map((l) => html`<div class="setting">${ic('link')}
        <div class="txt"><b>${ACCESS_LABEL[l.access]} <span class="tag ${STATUS_TAG[l.status]}">${l.status}</span>
          ${l.has_password ? html`<span class="tag">${ic('lock')} Password</span>` : nothing}</b>
          <span class="muted small">Expires ${dateTime(l.expires_at)}${l.max_downloads ? ` · ${l.downloads} of ${l.max_downloads} downloads` : ''}
            ${l.review_note ? html`<br />Admin: ${l.review_note}` : nothing}</span></div>
        ${l.token
          ? html`<button class="icon-btn" title="Copy link" aria-label="Copy link" @click=${() => navigator.clipboard?.writeText(linkUrl(l.token!)).then(
              () => this.toast('Link copied.'), () => this.toast('Copy failed.', true))}>${ic('copy')}</button>`
          : nothing}
        ${l.status === 'revoked' ? nothing : html`
          <button class="icon-btn" title="Change" aria-label="Change link" @click=${() => this.linkDialog(item, l)}>${ic('edit')}</button>
          <button class="icon-btn" title="Turn off" aria-label="Turn off link" @click=${() => this.act(async () => {
            await api('DELETE', `/links/${l.id}`);
            await load();
          })}>${ic('close')}</button>`}
      </div>`)}
      <div class="actions">
        <button class="btn tonal" @click=${() => this.linkDialog(item)}>${ic('link')} Request a link</button>
        <button class="btn filled" @click=${() => { this.closeLayers(); if (this.view.name === 'shared' || this.view.name === 'drive') this.load(); }}>Done</button>
      </div>`);
    load();
  }

  private linkDialog(item: Pick<Item, 'id' | 'name' | 'kind' | 'owner_name'>, existing?: LinkView) {
    const accesses: LinkAccess[] = item.kind === 'folder' ? ['view', 'download', 'edit', 'file_drop'] : ['view', 'download'];
    const state = { access: existing?.access ?? 'download' as LinkAccess };
    const week = new Date(Date.now() + 7 * 86400000);
    const back = () => this.shareDialog(item);
    const submit = (e: Event) => {
      const f = this.form(e);
      const body = {
        access: f.access,
        expires_at: endOfDay(f.expires),
        password: f.password || null,
        remove_password: f.remove_password === 'on',
        max_downloads: f.max_downloads ? Number(f.max_downloads) : null,
        reason: f.reason,
      };
      this.act(async () => {
        if (existing) await api('PATCH', `/links/${existing.id}`, body);
        else await api('POST', `/items/${item.id}/links`, body);
        this.toast(existing ? 'Link changed. It needs approval again.' : 'Link requested. It works once an admin approves it.');
        back();
      });
    };
    this.openDialog(() => html`<h2>${existing ? 'Change link' : 'Request a link'} for “${item.name}”</h2>
      <form @submit=${submit}>
        <div class="field"><label for="la">Access</label>
          <select class="input" id="la" name="access" @change=${(e: Event) => { state.access = (e.target as HTMLSelectElement).value as LinkAccess; this.r(); }}>
            ${accesses.map((a) => html`<option value=${a} ?selected=${a === state.access}>${ACCESS_LABEL[a]}</option>`)}
          </select></div>
        <p class="muted small">${ACCESS_HELP[state.access]}</p>
        <div class="field"><label for="le">Expires at the end of</label>
          <input class="input" id="le" name="expires" type="date" required min=${dayInput(new Date())}
            .value=${dayInput(existing ? new Date(existing.expires_at) : week)} /></div>
        <div class="field"><label for="lp">Password ${existing?.has_password ? '(leave empty to keep the current one)' : '(optional)'}</label>
          <input class="input" id="lp" name="password" type="password" minlength="12" autocomplete="new-password" /></div>
        ${existing?.has_password
          ? html`<label class="row small"><input type="checkbox" name="remove_password" /> Remove the password</label>`
          : nothing}
        ${state.access === 'file_drop' || state.access === 'view'
          ? nothing
          : html`<div class="field"><label for="lm">Download limit (optional)</label>
              <input class="input" id="lm" name="max_downloads" type="number" min="1" max="10000" .value=${existing?.max_downloads ? String(existing.max_downloads) : ''} /></div>`}
        <div class="field"><label for="lr">Why is this link needed?</label>
          <textarea class="input" id="lr" name="reason" required maxlength="500" rows="3" .value=${existing?.reason ?? ''}></textarea></div>
        <p class="muted small">An admin reviews every link before it works. Any change sends it for review again.</p>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions">
          <button type="button" class="btn text" @click=${back}>Back</button>
          <button class="btn filled" ?disabled=${this.busy}>${existing ? 'Save and send for approval' : 'Send for approval'}</button>
        </div>
      </form>`);
  }

  // Search, Recent and Starred

  private renderHits(title: string, icon: string, emptyTitle: string, emptyText: string) {
    return html`<section class="panel">
        <div class="head"><h1 class="grow">${title}</h1></div>
        ${this.pageError ? this.renderError() : nothing}
        ${!this.loading && !this.results.length && !this.pageError
          ? html`<div class="empty"><div class="shape-hero soft">${ic(icon)}</div><h2>${emptyTitle}</h2>
              <p class="muted">${emptyText}</p></div>`
          : nothing}
        ${this.renderList(this.results, true)}
      </section>
      ${this.showDetails ? this.renderDetails() : nothing}`;
  }

  // Trash

  private renderTrash() {
    const days = this.settingsDays();
    return html`<section class="panel">
      <div class="head"><h1 class="grow">Trash</h1>
        ${this.trashItems.length && this.me!.role !== 'readonly'
          ? html`<button class="btn tonal" @click=${() => this.emptyTrash()}>${ic('trash')} Empty trash</button>`
          : nothing}</div>
      <div class="notice info">${ic('info')}<div>Items in trash are deleted forever after ${days}. Restoring a folder brings back everything inside it.</div></div>
      ${this.pageError ? this.renderError() : nothing}
      ${!this.loading && !this.trashItems.length && !this.pageError
        ? html`<div class="empty"><div class="shape-hero soft">${ic('trash')}</div><h2>Trash is empty</h2></div>`
        : nothing}
      ${this.trashItems.length
        ? html`<div class="table-wrap"><table>
            <thead><tr><th>Name</th><th>Trashed</th><th>Size</th><th></th></tr></thead>
            <tbody>${this.trashItems.map(
              (i) => html`<tr>
                <td class="wrap"><div class="namecell">${itemIcon(i)}<span>${i.name}</span></div></td>
                <td class="muted">${ago(i.trashed_at)}</td>
                <td class="muted">${i.kind === 'folder' ? '—' : bytes(i.size)}</td>
                <td><div class="row end nowrap">
                  <button class="btn text" @click=${() => this.restore(i, true)}>${ic('restore')} Restore</button>
                  <button class="btn text" @click=${() => this.deleteForever(i)}>Delete forever</button></div></td>
              </tr>`,
            )}</tbody></table></div>`
        : nothing}
    </section>`;
  }

  private settingsDays(): string {
    const d = this.settings?.trash_days;
    return d ? `${d} days` : 'the period your admin set';
  }

  private async restore(item: Item, fromTrash: boolean) {
    try {
      const back = await api<Item>('POST', `/items/${item.id}/restore`);
      this.toast(back.parent_id === item.parent_id ? `Restored “${item.name}”.` : `Restored “${item.name}” to My Drive because its folder is in trash.`);
      if (fromTrash || this.view.name === 'drive') await this.load();
    } catch (e) {
      if (!this.handleAuth(e)) this.toast(this.message(e), true);
    }
  }

  private confirm(title: string, body: string, action: string, run: () => Promise<void>) {
    this.openDialog(() => html`<h2>${title}</h2><p class="muted">${body}</p>
      ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
      <div class="actions">
        <button class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
        <button class="btn danger" ?disabled=${this.busy} @click=${() => this.act(async () => {
          const shown = this.dialog;
          await run();
          if (this.dialog === shown) this.closeLayers();
        })}>${action}</button>
      </div>`);
  }

  private deleteForever(item: Item) {
    this.confirm(`Delete “${item.name}” forever?`, 'This cannot be undone. The file data is removed from the disk.', 'Delete forever', async () => {
      await api('DELETE', `/items/${item.id}`);
      this.toast(`Deleted “${item.name}” forever.`);
      await this.load();
    });
  }

  private emptyTrash() {
    this.confirm('Empty trash?', `All ${this.trashItems.length} items in trash are deleted forever. This cannot be undone.`, 'Empty trash', async () => {
      await api('POST', '/trash/empty');
      this.toast('Trash emptied.');
      await this.load();
    });
  }

  // Uploads

  private pick(id: string) {
    this.closeLayers();
    this.querySelector<HTMLInputElement>(`#${id}`)?.click();
  }

  private picked(e: Event, folder: boolean) {
    const input = e.target as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = '';
    if (!files.length) return;
    if (folder) this.uploadFolder(files);
    else this.queue(files, this.listing!.folder?.id ?? null);
  }

  private dropped(e: DragEvent) {
    e.preventDefault();
    this.dragging = false;
    this.r();
    const dt = e.dataTransfer;
    if (!dt) return;
    const dirs = Array.from(dt.items).filter((i) => i.webkitGetAsEntry?.()?.isDirectory);
    const files = Array.from(dt.files).filter((f) => !dirs.some((d) => d.getAsFile()?.name === f.name));
    if (dirs.length) this.toast('Folders cannot be dropped. Use + then Upload folder.', true);
    if (files.length) this.queue(files, this.listing!.folder?.id ?? null);
  }

  private async uploadFolder(files: File[]) {
    const l = this.listing!;
    const ownerId = l.owner.id;
    const made = new Map<string, string | null>([['', l.folder?.id ?? null]]);
    const ensure = async (dir: string): Promise<string | null> => {
      if (made.has(dir)) return made.get(dir)!;
      const cut = dir.lastIndexOf('/');
      const parent = await ensure(cut < 0 ? '' : dir.slice(0, cut));
      const name = cut < 0 ? dir : dir.slice(cut + 1);
      const created = await api<Item>('POST', '/folders', { parent_id: parent, owner_id: ownerId, name });
      made.set(dir, created.id);
      return created.id;
    };
    try {
      const entries: { file: File; parent: string | null }[] = [];
      for (const file of files) {
        const rel = file.webkitRelativePath || file.name;
        const cut = rel.lastIndexOf('/');
        entries.push({ file, parent: await ensure(cut < 0 ? '' : rel.slice(0, cut)) });
      }
      await this.load();
      for (const { file, parent } of entries) this.enqueue(file, parent, ownerId, 'fail');
      this.pump();
    } catch (e) {
      if (this.handleAuth(e)) return;
      const top = (files[0].webkitRelativePath || '').split('/')[0];
      this.toast(e instanceof ApiError && e.code === 'NAME_CONFLICT' ? `A folder named “${top}” already exists here.` : this.message(e), true);
      await this.load();
    }
  }

  private queue(files: File[], parentId: string | null) {
    const ownerId = this.listing!.owner.id;
    // The server stores accented letters as one character; a Mac can send them as two.
    const key = (name: string) => name.normalize('NFC').toLowerCase();
    const taken = new Set(this.listing!.items.map((i) => key(i.name)));
    const clashes = files.filter((f) => taken.has(key(f.name)));
    const add = (conflict: Conflict, only?: File[]) => {
      for (const f of only ?? files) this.enqueue(f, parentId, ownerId, conflict);
      this.pump();
    };
    if (!clashes.length) return add('fail');
    const clashFolder = clashes.some((f) => this.listing!.items.find((i) => key(i.name) === key(f.name))?.kind === 'folder');
    this.openDialog(() => html`<h2>${clashes.length === 1 ? `“${clashes[0].name}” already exists` : `${clashes.length} files already exist`}</h2>
      <p class="muted">Choose what to do with files whose names are already in this folder.</p>
      ${clashFolder ? html`<p class="muted small">A file cannot replace a folder. Those files are kept as separate copies.</p>` : nothing}
      <div class="actions">
        <button class="btn text" @click=${() => {
          this.closeLayers();
          const rest = files.filter((f) => !clashes.includes(f));
          if (rest.length) add('fail', rest);
        }}>Skip them</button>
        <button class="btn tonal" @click=${() => { this.closeLayers(); add('rename'); }}>Keep both</button>
        <button class="btn filled" @click=${() => { this.closeLayers(); add(clashFolder ? 'rename' : 'replace'); }}>Replace</button>
      </div>`);
  }

  private enqueue(file: File, parentId: string | null, ownerId: string, conflict: Conflict, base = '/uploads') {
    this.uploads = [
      ...this.uploads,
      {
        key: ++this.seq, base, file, name: file.name, parentId, ownerId, conflict,
        shrink: base === '/uploads' && this.shrinkOptions?.enabled ? this.uploadShrink : '', shrinkNote: '',
        id: null, sent: 0, status: 'waiting', error: '', abort: null,
      },
    ];
    this.r();
  }

  private async pump() {
    if (this.uploading) return;
    this.uploading = true;
    try {
      for (;;) {
        const next = this.uploads.find((u) => u.status === 'waiting');
        if (!next) break;
        await this.send(next);
      }
    } finally {
      this.uploading = false;
      this.r();
    }
    if (this.view.name === 'drive' || this.view.name === 'link') this.load();
  }

  private async send(u: Upload) {
    u.status = 'uploading';
    u.error = '';
    this.r();
    try {
      if (!u.id) {
        const st = await api<UploadState>('POST', u.base, {
          parent_id: u.parentId,
          owner_id: u.ownerId,
          name: u.name,
          size: u.file.size,
          on_conflict: u.conflict,
        });
        u.id = st.id;
        u.sent = st.received;
        if (u.status !== 'uploading') {
          await this.discardUpload(u.base, st.id);
          return;
        }
      } else {
        u.sent = (await api<UploadState>('GET', `${u.base}/${u.id}`)).received;
      }
      while (u.sent < u.file.size) {
        if (u.status !== 'uploading') return;
        const end = Math.min(u.file.size, u.sent + PIECE);
        u.abort = new AbortController();
        const res = await fetch(`/api/v1${u.base}/${u.id}`, {
          signal: u.abort.signal,
          method: 'PUT',
          headers: { 'X-Drivik': '1', 'Upload-Offset': String(u.sent), 'Content-Type': 'application/octet-stream' },
          credentials: 'same-origin',
          body: u.file.slice(u.sent, end),
        });
        const data = await res.json().catch(() => ({}));
        if (!res.ok) throw new ApiError(res.status, data.code ?? 'ERROR', data.message ?? `Upload failed (${res.status}).`);
        u.sent = (data as UploadState).received;
        this.r();
      }
      if (u.status !== 'uploading') return;
      const item = await api<Item>('POST', `${u.base}/${u.id}/complete`);
      u.status = 'done';
      if (u.shrink) {
        try {
          await api('POST', `/items/${item.id}/shrink`, { level: u.shrink });
          u.shrinkNote = `Queued for shrinking (${LEVEL_LABEL[u.shrink]}).`;
        } catch (e) {
          u.shrinkNote = `Not queued for shrinking: ${this.message(e)}`;
        }
      }
    } catch (e) {
      if (this.handleAuth(e)) {
        u.status = 'failed';
        return;
      }
      if (u.status !== 'uploading') return;
      u.status = 'failed';
      u.error = e instanceof ApiError && e.code === 'NAME_CONFLICT' ? 'A file with this name now exists here. Rename or remove it, then retry.' : this.message(e);
      if (e instanceof ApiError && e.status === 404) u.id = null;
    } finally {
      this.r();
    }
  }

  private async cancelUpload(u: Upload) {
    const id = u.id;
    u.status = 'cancelled';
    u.abort?.abort();
    this.r();
    if (id) await this.discardUpload(u.base, id);
  }

  private async discardUpload(base: string, id: string) {
    for (let attempt = 0; ; attempt++) {
      try {
        await api('DELETE', `${base}/${id}`);
        return;
      } catch (e) {
        if (e instanceof ApiError && e.code === 'UPLOAD_BUSY' && attempt < 20) {
          await new Promise((done) => setTimeout(done, 250));
          continue;
        }
        if (!(e instanceof ApiError && e.status === 404)) this.toast(this.message(e), true);
        return;
      }
    }
  }

  private retryUpload(u: Upload) {
    u.status = 'waiting';
    this.pump();
  }

  /** "Shrink after upload", remembered in this browser. Changing it also applies to files still uploading. */
  private shrinkPicker() {
    if (!this.shrinkOptions?.enabled) return nothing;
    const pending = this.uploads.filter((u) => u.base === '/uploads' && (u.status === 'waiting' || u.status === 'uploading'));
    const level = this.uploadShrink;
    return html`<div class="shrink-pick">
      <label class="row small">${ic('compress')}<span class="grow">Shrink after upload</span>
        <select class="input sm" aria-label="Shrink after upload" @change=${(e: Event) => {
          const value = (e.target as HTMLSelectElement).value as Level | '';
          this.uploadShrink = value;
          localStorage.setItem('drivik.shrink', value);
          for (const u of pending) u.shrink = value;
          this.r();
        }}>
          <option value="" ?selected=${!level}>Off</option>
          ${LEVELS.map((l) => html`<option value=${l} ?selected=${level === l}>${LEVEL_LABEL[l]}</option>`)}
        </select></label>
      ${level ? html`<p class="small muted flush">${pending.length ? levelHint(level, pending.map((u) => u.name)) : levelHint(level, [])}</p>` : nothing}
    </div>`;
  }

  private canWrite(item: Item) {
    const v = this.view.name;
    return v === 'search' || v === 'recent' || v === 'starred' ? !!item.can_write
      : v === 'shared' ? (item as SharedItem).role === 'editor' && this.me!.role !== 'readonly'
      : !!this.listing?.can_write;
  }

  private shrinkDialog(item: Item) {
    let level: Level = this.shrinkOptions?.default_level ?? 'low';
    this.openDialog(() => html`<h2>Shrink “${item.name}”</h2>
      <p class="muted small">Drivik makes a smaller copy. The original is kept for a while, so you can download or restore it from the versions in Details.</p>
      <div class="group" role="group" aria-label="Level">
        ${LEVELS.map((l) => html`<button type="button" class=${l === level ? 'on' : ''} aria-pressed=${l === level} @click=${() => {
          level = l;
          this.r();
        }}>${LEVEL_LABEL[l]}</button>`)}
      </div>
      <p class="small ${lossy(level, item.name) ? '' : 'muted'}">${levelHint(level, [item.name])}</p>
      ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
      <div class="actions">
        <button type="button" class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
        <button class="btn filled" ?disabled=${this.busy} @click=${() => this.act(async () => {
          await api('POST', `/items/${item.id}/shrink`, { level });
          this.closeLayers();
          this.toast(`“${item.name}” is queued for shrinking.`);
          this.showShrink(item);
        })}>Shrink</button>
      </div>`);
  }

  /** Opens Details on the item and loads its shrink state. */
  private showShrink(item: Item) {
    this.selected = item;
    if (!this.showDetails) this.toggleDetails();
    this.loadShrink(item);
  }

  private async loadShrink(item: Item) {
    this.shrinkFetching = item.id;
    const before = this.shrinkInfo?.id === item.id ? this.shrinkInfo.state.job?.status : undefined;
    try {
      const state = await api<ShrinkState>('GET', `/items/${item.id}/shrink`);
      this.shrinkInfo = { id: item.id, state };
      const status = state.job?.status;
      clearTimeout(this.shrinkTimer);
      if (status === 'queued' || status === 'running') {
        this.shrinkTimer = window.setTimeout(() => {
          if (this.selected?.id === item.id && this.showDetails) this.loadShrink(this.selected);
        }, 2000);
      } else if (before === 'queued' || before === 'running') {
        await this.refreshSelected(item.id);
      }
    } catch {
      // Clearing it would make the next render ask again, and again.
      this.shrinkInfo = { id: item.id, state: { job: null, shrunk: null } };
    } finally {
      this.shrinkFetching = '';
      this.r();
    }
  }

  /** Reloads the page's items after a file's name or size changed, and the details if they show it. */
  private async refreshSelected(id: string) {
    await this.load();
    if (this.selected?.id === id) this.selected = this.shown().find((i) => i.id === id) ?? this.selected;
  }

  /** Activity and old versions are for the owner, editors and admins. */
  private insider(item: Item) {
    return this.canWrite(item) || item.owner_id === this.me!.id || this.me!.role === 'admin';
  }

  private renderVersions(item: Item) {
    if (item.kind !== 'file' || item.trashed_at || !this.insider(item)) return nothing;
    if (this.versions?.id !== item.id || this.versions.at !== item.updated_at) {
      const now = { id: item.id, at: item.updated_at, list: null as FileVersion[] | null, error: '' };
      this.versions = now;
      api<FileVersion[]>('GET', `/items/${item.id}/versions`)
        .then((list) => (now.list = list))
        .catch((e) => (now.error = this.message(e)))
        .finally(() => this.r());
    }
    const { list, error } = this.versions;
    if (error) return html`<p class="small error-text">${error}</p>`;
    if (!list || list.length < 2) return nothing;
    const restore = (v: FileVersion) => this.confirm(`Restore the version from ${dateTime(v.created_at)}?`,
      'The current content joins the earlier versions, so you can go back. If an admin turned earlier versions off, it is deleted.', 'Restore', async () => {
        await api('POST', `/items/${item.id}/versions/${v.id}/restore`);
        this.toast('The earlier version is back.');
        this.shrinkInfo = null;
        await this.refreshSelected(item.id);
      });
    return html`<div class="versions">
      <h3 class="section-label">${ic('history')} Versions</h3>
      ${list.map((v) => html`<div class="ver">
        <div class="grow">
          <div>${v.current ? 'Now' : dateTime(v.created_at)}
            ${v.kind ? html`<span class="tag">${v.kind === 'original' ? 'Original' : 'Shrunk'}</span>` : nothing}</div>
          <div class="small muted flush">${bytes(v.size)}, ${v.by_id === this.me!.id ? 'you' : v.by_name ?? 'a link visitor'}</div>
          ${v.current || v.name === item.name ? nothing : html`<div class="small muted flush">${v.name}</div>`}
          ${v.keep_until ? html`<div class="small muted flush">Kept until ${date(v.keep_until)}</div>` : nothing}
        </div>
        ${v.current
          ? nothing
          : html`<a class="icon-btn" href="/api/v1/items/${item.id}/versions/${v.id}/content" download title="Download"
                aria-label=${`Download the version from ${dateTime(v.created_at)}`}>${ic('download')}</a>
              ${this.canWrite(item)
                ? html`<button class="icon-btn" title="Restore" aria-label=${`Restore the version from ${dateTime(v.created_at)}`}
                    @click=${() => restore(v)}>${ic('restore')}</button>`
                : nothing}`}
      </div>`)}
    </div>`;
  }

  private renderActivity(item: Item) {
    if (!this.insider(item)) return nothing;
    if (this.activity?.id !== item.id) {
      const now = { id: item.id, entries: null as ActivityEntry[] | null, error: '' };
      this.activity = now;
      api<ActivityEntry[]>('GET', `/items/${item.id}/activity`)
        .then((entries) => (now.entries = entries))
        .catch((e) => (now.error = this.message(e)))
        .finally(() => this.r());
    }
    const { entries, error } = this.activity!;
    return html`<div class="activity">
      <h3 class="section-label">Activity</h3>
      ${error ? html`<p class="small error-text">${error}</p>` : nothing}
      ${entries?.length === 0 ? html`<p class="small muted">Nothing recorded yet.</p>` : nothing}
      ${entries?.map((e) => html`<div class="act"><span>${e.who} ${ACTIVITY[e.action]?.(e.file ? `“${e.file}”` : 'this', e) ?? e.action}</span>
        <span class="small muted" title=${dateTime(e.at)}>${ago(e.at)}</span></div>`)}
    </div>`;
  }

  // Preview

  private async preview(files: Viewer['files'], at: number, base = '/items', download = true) {
    const first = !this.viewer;
    const v: Viewer = {
      files, at, base, download, info: null, text: '', truncated: false, error: '', unplayable: false,
      opener: this.viewer ? this.viewer.opener : document.activeElement,
    };
    this.viewer = v;
    this.closeLayers();
    // The browser's Back button closes the preview, not the folder under it.
    if (first) {
      history.pushState(null, '');
      this.updateComplete.then(() => this.querySelector<HTMLElement>('.viewer .close')?.focus());
    }
    const url = `${base}/${files[at].id}/preview`;
    try {
      v.info = await api<PreviewInfo>('GET', `${url}/info`);
      if (v.info.view === 'text') Object.assign(v, await api<{ text: string; truncated: boolean }>('GET', `${url}/text`));
    } catch (e) {
      if (this.handleAuth(e)) return;
      v.error = this.message(e);
    }
    this.r();
  }

  private closePreview() {
    history.back();
  }

  private hidePreview() {
    const opener = this.viewer?.opener;
    this.viewer = null;
    this.r();
    if (opener instanceof HTMLElement) this.updateComplete.then(() => opener.focus());
  }

  private stepPreview(by: number) {
    const v = this.viewer;
    if (v && v.files[v.at + by]) this.preview(v.files, v.at + by, v.base, v.download);
  }

  private renderViewer() {
    const v = this.viewer;
    if (!v) return nothing;
    const file = v.files[v.at];
    const url = `/api/v1${v.base}/${file.id}`;
    const many = v.files.length > 1;
    const step = (by: number, icon: string, label: string) =>
      html`<button class="icon-btn step" title=${label} aria-label=${label} ?disabled=${!v.files[v.at + by]} @click=${() => this.stepPreview(by)}>${ic(icon)}</button>`;
    return html`<div class="viewer" role="dialog" aria-modal="true" aria-label="Preview of ${file.name}">
      <header>
        <button class="icon-btn close" title="Close" aria-label="Close preview" @click=${() => this.closePreview()}>${ic('close')}</button>
        ${itemIcon({ kind: 'file', name: file.name })}
        <div class="grow ellipsis"><b>${file.name}</b> <span class="muted small">${bytes(file.size)}${many ? ` · ${v.at + 1} of ${v.files.length}` : ''}</span></div>
        ${v.download
          ? html`<a class="btn tonal" href="${url}/content" download=${file.name}>${ic('download')} Download</a>`
          : nothing}
      </header>
      <div class="stage">
        ${many ? step(-1, 'back', 'Previous file') : nothing}
        ${keyed(file.id, html`<div class="shown">${this.previewBody(v, file, url)}</div>`)}
        ${many ? step(1, 'chev', 'Next file') : nothing}
      </div>
    </div>`;
  }

  private previewBody(v: Viewer, file: Viewer['files'][number], url: string) {
    const failed = () => {
      v.unplayable = true;
      this.r();
    };
    const message = (text: string) => html`<div class="empty"><div class="shape-hero soft">${ic(KIND_ICON[fileKind({ kind: 'file', name: file.name })])}</div>
      <h2>${text}</h2>${v.download ? html`<p class="muted">Download it to open it in another app.</p>` : nothing}</div>`;
    if (v.error) return html`<div class="empty"><h2>${v.error}</h2></div>`;
    if (!v.info) return html`<p class="muted" role="status">Opening…</p>`;
    if (v.unplayable) return message('Your browser can’t play this file');
    const { view, pages } = v.info;
    if (view === 'pages') {
      return html`<div class="pages ${pages > 1 ? 'many' : ''}">${Array.from({ length: pages }, (_, i) => html`<img loading="lazy"
        alt=${pages > 1 ? `Page ${i + 1} of ${pages}` : file.name} src="${url}/preview/${i + 1}" />`)}</div>`;
    }
    if (view === 'video') {
      // A codec the browser lacks can still play as sound with no picture.
      return html`<video controls autoplay src="${url}/preview/stream" @error=${failed}
        @loadedmetadata=${(e: Event) => (e.target as HTMLVideoElement).videoWidth || failed()}></video>`;
    }
    if (view === 'audio') return html`<audio controls autoplay src="${url}/preview/stream" @error=${failed}></audio>`;
    if (view === 'text') {
      return html`<pre tabindex="0">${v.text}</pre>${v.truncated ? html`<p class="muted small">Only the first megabyte is shown.</p>` : nothing}`;
    }
    return message('No preview for this file');
  }

  // Keyboard

  private shortcutsDialog() {
    this.openDialog(() => html`<h2>Keyboard shortcuts</h2>
      <dl class="kv">${SHORTCUTS.map(([key, what]) => html`<dt><kbd>${key}</kbd></dt><dd>${what}</dd>`)}</dl>
      <div class="actions"><button class="btn filled" @click=${() => this.closeLayers()}>Done</button></div>`);
  }

  private keyPressed(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (this.dialog || this.menu || this.fabOpen) this.closeLayers();
      else if (this.viewer) this.closePreview();
      return;
    }
    const target = e.target instanceof HTMLElement ? e.target : document.body;
    if (e.ctrlKey || e.metaKey || e.altKey || target.closest('input, textarea, select, video, audio')) return;
    if (this.dialog || this.menu) return;
    if (this.viewer) {
      if (e.key === 'ArrowLeft') this.stepPreview(-1);
      if (e.key === 'ArrowRight') this.stepPreview(1);
      return;
    }
    if (!this.me || this.view.name === 'link' || this.view.name === 'password') return;
    const row = target.closest<HTMLElement>('[data-item]');
    const item = row ? this.shown().find((i) => i.id === row.dataset.item) : this.selected;
    const done = this.shortcut(e.key, row, target === row, item ?? null);
    if (done) e.preventDefault();
  }

  /** Runs the shortcut for a key. Returns whether there was one. */
  private shortcut(key: string, row: HTMLElement | null, onRow: boolean, item: Item | null): boolean {
    const k = key.length === 1 ? key.toLowerCase() : key;
    if (k === '/') this.querySelector<HTMLInputElement>('.search input')?.focus();
    else if (k === '?') this.shortcutsDialog();
    else if (k === 'i') this.toggleDetails();
    else if (k.startsWith('Arrow')) return this.moveFocus(k, row);
    else if (k === 'Enter' && item && onRow) this.open(item);
    else if (k === 's' && item && !this.listing?.admin_view) this.toggleStar(item);
    else if (k === 'F2' && item && this.canWrite(item)) this.rename(item);
    else if (k === 'Delete' && item && this.canWrite(item)) this.trash(item);
    else if (k === 'n' && this.listing?.can_write) this.newFolder();
    else if (k === 'u' && this.listing?.can_write) this.pick('pick-files');
    else return false;
    return true;
  }

  private moveFocus(key: string, from: HTMLElement | null): boolean {
    const all = [...this.querySelectorAll<HTMLElement>('.panel [data-item]')];
    const here = from ?? all.find((el) => el.dataset.item === this.selected?.id);
    if (!all.length) return false;
    let next: HTMLElement | undefined = all[0];
    if (here && (key === 'ArrowLeft' || key === 'ArrowRight')) next = all[all.indexOf(here) + (key === 'ArrowLeft' ? -1 : 1)];
    else if (here) {
      const a = here.getBoundingClientRect();
      const distance = (el: HTMLElement) => {
        const b = el.getBoundingClientRect();
        // The nearest row first, then the nearest item in it.
        return Math.abs(b.top - a.top) * 1000 + Math.abs(b.left - a.left);
      };
      next = all
        .filter((el) => (key === 'ArrowDown' ? el.getBoundingClientRect().top >= a.bottom : el.getBoundingClientRect().bottom <= a.top))
        .sort((x, y) => distance(x) - distance(y))[0];
    }
    if (next) {
      next.focus();
      this.selected = this.shown().find((i) => i.id === next.dataset.item) ?? null;
      this.r();
    }
    return true;
  }

  private renderShrink(item: Item) {
    if (item.kind !== 'file' || item.trashed_at) return nothing;
    if (this.shrinkInfo?.id !== item.id) {
      if (this.shrinkFetching !== item.id) {
        this.shrinkFetching = item.id;
        queueMicrotask(() => this.loadShrink(item));
      }
      return nothing;
    }
    const { job, shrunk } = this.shrinkInfo.state;
    const writable = this.canWrite(item);
    const active = job?.status === 'queued' || job?.status === 'running';
    const jobText = !job || (shrunk && job.status === 'done') ? ''
      : job.status === 'queued' ? `Waiting to shrink (${LEVEL_LABEL[job.level]}).`
      : job.status === 'running' ? `Shrinking (${LEVEL_LABEL[job.level]})… ${job.progress ? `${job.progress}%` : ''}`
      : job.status === 'failed' ? `Shrinking failed: ${job.note ?? ''}`
      : job.status === 'no_gain' ? `Kept as it was: ${job.note ?? ''}`
      : job.status === 'cancelled' ? 'Shrinking was cancelled.' : '';
    return html`<div class="shrink-box">
      <h3 class="section-label">${ic('compress')} Shrinking</h3>
      ${jobText ? html`<p class="small ${job?.status === 'failed' ? 'error-text' : 'muted'}">${jobText}</p>` : nothing}
      ${shrunk
        ? html`<dl class="kv">
            <dt>Original</dt><dd>${bytes(shrunk.original_size)}</dd>
            <dt>Now</dt><dd>${bytes(item.size)} (${saved(shrunk.original_size, item.size)}% smaller)</dd>
            ${shrunk.level ? html`<dt>Level</dt><dd>${LEVEL_LABEL[shrunk.level]}</dd>` : nothing}
          </dl>
          ${shrunk.note ? html`<p class="small muted">${shrunk.note}</p>` : nothing}
          ${shrunk.original_kept
            ? html`<p class="small muted">${shrunk.keep_until ? `The original is kept until ${date(shrunk.keep_until)}.` : 'The original is kept.'}</p>`
            : html`<p class="small muted">The original was deleted.</p>`}`
        : writable && !active && this.shrinkOptions?.enabled
          ? html`<button class="btn text" @click=${() => this.shrinkDialog(item)}>${ic('compress')} Shrink…</button>`
          : nothing}
    </div>`;
  }

  private renderUploads() {
    if (!this.uploads.length) return nothing;
    const active = this.uploads.filter((u) => u.status === 'waiting' || u.status === 'uploading').length;
    const done = this.uploads.filter((u) => u.status === 'done').length;
    return html`<div class="uploads" role="region" aria-label="Uploads">
      <div class="head tight">
        <h3 class="grow">${active ? `Uploading ${active} ${active === 1 ? 'item' : 'items'}` : `${done} ${done === 1 ? 'upload' : 'uploads'} complete`}</h3>
        ${!active ? html`<button class="icon-btn" aria-label="Close uploads" @click=${() => { this.uploads = []; this.r(); }}>${ic('close')}</button>` : nothing}
      </div>
      ${active ? this.shrinkPicker() : nothing}
      ${this.uploads.map((u) => {
        const frac = u.file.size ? u.sent / u.file.size : u.status === 'done' ? 1 : 0;
        return html`<div class="up">
          <div class="l">${itemIcon({ kind: 'file', name: u.name })}<span class="grow ellipsis" title=${u.name}>${u.name}</span>
            ${u.status === 'done' ? html`<span class="tag ok">${ic('check')} Done</span>` : nothing}
            ${u.status === 'cancelled' ? html`<span class="tag">Cancelled</span>` : nothing}
            ${u.status === 'failed' ? html`<button class="btn text" @click=${() => this.retryUpload(u)}>Retry</button>` : nothing}
            ${u.status === 'waiting' || u.status === 'uploading' || u.status === 'failed'
              ? html`<button class="icon-btn" aria-label="Cancel upload of ${u.name}" title="Cancel" @click=${() => this.cancelUpload(u)}>${ic('close')}</button>`
              : nothing}
          </div>
          ${u.status === 'uploading' ? wave(u.key, frac) : nothing}
          <div class="small flush ${u.status === 'failed' ? 'error-text' : 'muted'}">
            ${u.status === 'failed' ? u.error : u.status === 'waiting' ? `Waiting · ${bytes(u.file.size)}` : `${bytes(u.sent)} of ${bytes(u.file.size)}`}
            ${u.shrinkNote ? html`<br />${u.shrinkNote}` : nothing}
          </div>
        </div>`;
      })}
    </div>`;
  }

  // Public link page

  private renderLinkPage(token: string, folder: string | null) {
    const info = this.linkInfo;
    const base = `/s/${token}`;
    const unlock = (e: Event) => {
      const f = this.form(e);
      this.act(async () => {
        await api('POST', `${base}/unlock`, { password: f.password });
        this.dialogError = '';
        this.linkInfo = null;
        await this.load();
      });
    };
    const upload = (e: Event) => {
      const input = e.target as HTMLInputElement;
      const files = Array.from(input.files ?? []);
      input.value = '';
      for (const file of files) this.enqueue(file, folder, '', 'rename', `${base}/uploads`);
      this.pump();
    };
    const uploadButton = html`<button class="btn filled" @click=${() => this.querySelector<HTMLInputElement>('#link-files')?.click()}>
      ${ic('upload')} Upload files</button>`;
    const downloads = info?.access === 'download' || info?.access === 'edit';
    const openFile = (id: string) => {
      const files = this.linkListing?.items.filter((i) => i.kind === 'file') ?? [{ id, name: info!.name!, size: info!.size ?? 0 }];
      this.preview(files, files.findIndex((f) => f.id === id), `${base}/items`, downloads);
    };
    let body: TemplateResult | typeof nothing = nothing;
    if (this.pageError) {
      body = html`<div class="empty"><div class="shape-hero soft">${ic('link')}</div><h2>Link not available</h2>
        <p class="muted">${this.pageError}</p></div>`;
    } else if (info?.needs_password) {
      body = html`<form class="narrow" @submit=${unlock}>
        <div class="shape-hero">${ic('lock')}</div>
        <h1>This link is protected</h1>
        <div class="field"><label for="lpw">Password</label>
          <input class="input" id="lpw" name="password" type="password" required autofocus autocomplete="off" /></div>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions"><button class="btn filled" ?disabled=${this.busy}>Open</button></div>
      </form>`;
    } else if (info?.kind === 'file') {
      body = html`<div class="empty">${itemIcon({ kind: 'file', name: info.name! })}
        <h2>${info.name}</h2><p class="muted">${bytes(info.size ?? 0)}</p>
        <div class="row center">
          ${info.can_preview ? html`<button class="btn filled" @click=${() => openFile(info.item_id!)}>${ic('eye')} Open</button>` : nothing}
          ${downloads
            ? html`<a class="btn ${info.can_preview ? 'tonal' : 'filled'}" href="/api/v1${base}/items/${info.item_id}/content" download>${ic('download')} Download</a>`
            : nothing}
        </div></div>`;
    } else if (info?.access === 'file_drop') {
      body = html`<div class="empty"><div class="shape-hero soft">${ic('upload')}</div>
        <h2>Send files to “${info.name}”</h2>
        <p class="muted">You can upload here, but you cannot see what is already in the folder.</p>${uploadButton}</div>`;
    } else if (info && this.linkListing) {
      const l = this.linkListing;
      const editable = info.access === 'edit';
      const open = (i: PublicItem) => (i.kind === 'folder' ? this.go(`${base}?f=${i.id}`) : info.can_preview && openFile(i.id));
      body = html`<div class="head">
          <nav class="crumbs" aria-label="Folder path">
            <a href=${base} @click=${this.nav}>${info.name}</a>
            ${l.path.map((c) => html`${ic('chev')}<a href="${base}?f=${c.id}" @click=${this.nav}>${c.name}</a>`)}
          </nav>
          <div class="grow"></div>${editable ? uploadButton : nothing}
        </div>
        ${!this.loading && !l.items.length ? html`<p class="muted">This folder is empty.</p>` : nothing}
        ${l.items.length
          ? html`<div class="table-wrap"><table>
              <thead><tr><th>Name</th><th>Modified</th><th>Size</th><th></th></tr></thead>
              <tbody>${l.items.map((i) => html`<tr class=${i.kind === 'folder' || info.can_preview ? 'click' : ''} tabindex="0"
                  @click=${() => open(i)} @keydown=${(e: KeyboardEvent) => e.key === 'Enter' && e.target === e.currentTarget && open(i)}>
                <td class="wrap"><div class="namecell">${itemIcon(i)}<span>${i.name}</span></div></td>
                <td class="muted">${date(i.updated_at)}</td>
                <td class="muted">${i.kind === 'folder' ? '—' : bytes(i.size)}</td>
                <td @click=${(e: Event) => e.stopPropagation()}><div class="row end nowrap">
                  ${i.kind === 'file' && downloads
                    ? html`<a class="icon-btn" href="/api/v1${base}/items/${i.id}/content" download title="Download" aria-label="Download ${i.name}">${ic('download')}</a>`
                    : nothing}
                  ${editable
                    ? html`<button class="icon-btn" title="Rename" aria-label="Rename ${i.name}" @click=${() =>
                        this.nameDialog(`Rename ${i.kind}`, 'New name', i.name, 'Rename', async (name) => {
                          await api('POST', `${base}/items/${i.id}/rename`, { name });
                          await this.load();
                        })}>${ic('edit')}</button>
                      <button class="icon-btn" title="Delete" aria-label="Delete ${i.name}" @click=${() =>
                        this.confirm(`Delete “${i.name}”?`, 'It moves to the owner’s trash.', 'Delete', async () => {
                          await api('POST', `${base}/items/${i.id}/trash`);
                          await this.load();
                        })}>${ic('trash')}</button>`
                    : nothing}
                </div></td>
              </tr>`)}</tbody></table></div>`
          : nothing}`;
    }
    return html`<div class="link-page" ?inert=${!!this.viewer}>
        <header class="topbar"><span class="logo"><span class="mark"></span><span>Drivik</span></span>
          <div class="grow"></div>
          <button class="icon-btn" title="Theme" aria-label="Toggle dark mode" @click=${() => this.toggleTheme()}>${ic('dark')}</button></header>
        <main class="panel">${body}
          ${info?.expires_at
            ? html`<p class="muted small mt">Shared through Drivik. This link works until ${dateTime(info.expires_at)}${info.download_limit
                ? ` or ${info.download_limit} ${info.download_limit === 1 ? 'download' : 'downloads'}` : ''}.</p>`
            : nothing}
        </main>
      </div>
      ${this.renderViewer()}
      ${this.dialog
        ? html`<div class="scrim" @click=${(e: Event) => e.target === e.currentTarget && this.closeLayers()}>
            <div class="dialog" role="dialog" aria-modal="true">${this.dialog()}</div></div>`
        : nothing}
      ${this.renderUploads()} ${this.renderSnacks()}
      <input type="file" id="link-files" multiple hidden @change=${upload} />`;
  }

  // Sessions

  private openSessions() {
    this.sessionsDialog(
      '/me/sessions',
      html`<h2>Signed-in devices</h2><p class="muted">Sign out any device you do not recognise.</p>`,
      (s, load) =>
        s.current
          ? nothing
          : html`<button class="btn text" @click=${() => this.act(async () => {
              await api('DELETE', `/me/sessions/${s.id}`);
              await load();
            })}>Sign out</button>`,
    );
  }

  private appPasswordRow(p: AppPassword, action: TemplateResult | typeof nothing) {
    return html`<div class="setting">
      ${ic('key')}
      <div class="txt"><b>${p.name} ${p.read_only ? html`<span class="tag">Can only read</span>` : nothing}</b>
        <span class="muted small">Created ${dateTime(p.created_at)} · ${p.last_used ? `last used: ${ago(p.last_used)}, from ${p.last_ip ?? 'an unknown address'}` : 'never used'}</span></div>
      ${action}
    </div>`;
  }

  private appPasswords() {
    const state = { enabled: true, passwords: [] as AppPassword[], error: '', loaded: false };
    const load = async () => {
      try {
        Object.assign(state, await api<{ enabled: boolean; passwords: AppPassword[] }>('GET', '/me/app-passwords'));
      } catch (e) {
        state.error = this.message(e);
      }
      state.loaded = true;
      this.r();
    };
    const create = (e: Event) => {
      const f = this.form(e);
      this.act(async () => {
        const { password } = await api<{ password: string }>('POST', '/me/app-passwords', { name: f.name, read_only: f.read_only === 'on' });
        this.shownAppPassword(f.name.trim(), password);
      });
    };
    this.openDialog(() => html`<h2>App passwords</h2>
      <p class="muted">Open your files as a network drive (WebDAV) on a computer or phone. Every device gets a password of its own, so you can cut off a lost one alone.</p>
      ${state.error ? html`<p class="error-text">${state.error}</p>` : nothing}
      ${state.enabled ? nothing : html`<div class="notice info">${ic('info')}<div>Network drive access is turned off. An admin can turn it on in Settings.</div></div>`}
      ${state.passwords.map((p) => this.appPasswordRow(p, html`<button class="btn text" aria-label=${`Revoke ${p.name}`} @click=${() => this.act(async () => {
        await api('DELETE', `/me/app-passwords/${p.id}`);
        await load();
      })}>Revoke</button>`))}
      <form @submit=${create}>
        ${state.loaded && state.enabled && !state.error
          ? html`<div class="field mt"><label for="ap-name">New device</label>
              <input class="input" id="ap-name" name="name" required maxlength="64" placeholder="For example: Work laptop" /></div>
            <label class="setting"><div class="txt"><b>Can only read</b>
              <span class="muted small">The device can open files but not add, change or delete them.</span></div>
              <input type="checkbox" name="read_only" /></label>`
          : nothing}
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions">
          <button type="button" class="btn text" @click=${() => this.closeLayers()}>Close</button>
          ${state.loaded && state.enabled && !state.error ? html`<button class="btn filled" ?disabled=${this.busy}>Create password</button>` : nothing}
        </div>
      </form>`);
    load();
  }

  private shownAppPassword(name: string, password: string) {
    this.openDialog(() => html`<h2>Password for ${name}</h2>
      <p class="muted">Enter these on the device. The password is shown only once.</p>
      <dl class="kv">
        <dt>Address</dt><dd>${location.origin}/dav</dd>
        <dt>Username</dt><dd>${this.me!.username}</dd>
      </dl>
      <div class="secret">${password}</div>
      <div class="actions">
        ${this.copyButton(password)}
        <button class="btn filled" @click=${() => this.appPasswords()}>Done</button>
      </div>`);
  }

  private sessionsDialog(
    url: string,
    heading: TemplateResult,
    rowAction: (s: SessionInfo, load: () => Promise<void>) => TemplateResult | typeof nothing,
    passwordsUrl?: string,
    signOutAll?: (load: () => Promise<void>) => TemplateResult | typeof nothing,
  ) {
    const state = { list: [] as SessionInfo[], passwords: [] as AppPassword[], error: '', loaded: false };
    const load = async () => {
      try {
        state.list = await api<SessionInfo[]>('GET', url);
        if (passwordsUrl) state.passwords = await api<AppPassword[]>('GET', passwordsUrl);
      } catch (e) {
        state.error = this.message(e);
      }
      state.loaded = true;
      this.r();
    };
    this.openDialog(() => html`${heading}
      ${state.error ? html`<p class="error-text">${state.error}</p>` : nothing}
      ${state.loaded && !state.list.length && !state.error ? html`<p class="muted">Not signed in anywhere.</p>` : nothing}
      ${state.list.map(
        (s) => html`<div class="setting">
          ${ic('devices')}
          <div class="txt"><b>${device(s.user_agent)} ${s.current ? html`<span class="tag ok">This device</span>` : nothing}</b>
            <span class="muted small">${s.ip ?? 'Unknown IP'} · signed in ${dateTime(s.created_at)} · active ${ago(s.last_seen)}</span></div>
          ${rowAction(s, load)}
        </div>`,
      )}
      ${state.passwords.length ? html`<h3>App passwords</h3>${state.passwords.map((p) => this.appPasswordRow(p, nothing))}` : nothing}
      ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
      <div class="actions">
        ${signOutAll && (state.list.length || state.passwords.length) ? signOutAll(load) : nothing}
        <button class="btn filled" @click=${() => this.closeLayers()}>Done</button>
      </div>`);
    load();
  }

  // Admin

  private renderAdmin(tab: AdminTab) {
    const tabLink = (href: string, icon: string, label: string, on: boolean) =>
      html`<button class=${on ? 'on' : ''} aria-pressed=${on} @click=${() => this.go(href)}>${ic(icon)} ${label}</button>`;
    return html`<section class="panel">
      <div class="head">
        <h1 class="grow">Admin</h1>
        <div class="group" role="group" aria-label="Admin sections">
          ${tabLink('/admin', 'dashboard', 'Overview', tab === 'overview')}
          ${tabLink('/admin/users', 'people', 'Users', tab === 'users')}
          ${tabLink('/admin/access', 'shared', 'Access', tab === 'access')}
          ${tabLink('/admin/links', 'link', 'Links', tab === 'links')}
          ${tabLink('/admin/jobs', 'compress', 'Jobs', tab === 'jobs')}
          ${tabLink('/admin/audit', 'history', 'Audit log', tab === 'audit')}
          ${tabLink('/admin/settings', 'settings', 'Settings', tab === 'settings')}
        </div>
      </div>
      ${this.pageError ? this.renderError() : nothing}
      ${tab === 'overview' ? this.renderOverview() : nothing}
      ${tab === 'users' ? this.renderUsers() : nothing}
      ${tab === 'access' ? this.renderAccess() : nothing}
      ${tab === 'links' ? this.renderLinks() : nothing}
      ${tab === 'jobs' ? this.renderJobs() : nothing}
      ${tab === 'audit' ? this.renderAudit() : nothing}
      ${tab === 'settings' ? this.renderSettings() : nothing}
    </section>`;
  }

  private renderOverview() {
    const o = this.overview;
    if (!o) return nothing;
    const usedDisk = o.total_bytes - o.free_bytes;
    const pct = o.total_bytes ? (usedDisk / o.total_bytes) * 100 : 0;
    return html`
      <div class="stats">
        <div class="stat pri">
          <div class="row">${ic('storage')}<b>Disk</b></div>
          <div class="v">${bytes(o.free_bytes)} free</div>
          <div class="small">${bytes(usedDisk)} of ${bytes(o.total_bytes)} used on the data disk</div>
          <div class="bar"><i ${place({ width: `${pct.toFixed(1)}%` })}></i></div>
        </div>
        <div class="stat"><div class="row muted">${ic('folder')}<b>Drivik files</b></div>
          <div class="v">${bytes(o.used_bytes)}</div><div class="muted small">${o.files} files in ${o.folders} folders${o.old_version_bytes ? `, plus ${bytes(o.old_version_bytes)} in earlier versions` : ''}</div></div>
        <div class="stat ter"><div class="row">${ic('people')}<b>Users</b></div>
          <div class="v">${o.users_active}</div><div class="small">active · ${o.users_disabled} disabled</div></div>
        <div class="stat"><div class="row muted">${ic('upload')}<b>Uploads</b></div>
          <div class="v">${o.uploads_in_progress}</div><div class="muted small">in progress or paused</div></div>
        <div class="stat click" role="button" tabindex="0" @click=${() => this.go('/admin/links')}
          @keydown=${(e: KeyboardEvent) => e.key === 'Enter' && this.go('/admin/links')}>
          <div class="row muted">${ic('link')}<b>Share links</b></div>
          <div class="v">${o.links_active}</div><div class="muted small">active · ${o.links_pending} waiting for approval</div></div>
        <div class="stat click" role="button" tabindex="0" @click=${() => this.go('/admin/jobs')}
          @keydown=${(e: KeyboardEvent) => e.key === 'Enter' && this.go('/admin/jobs')}>
          <div class="row muted">${ic('compress')}<b>Shrink jobs</b></div>
          <div class="v">${o.jobs_running}</div><div class="muted small">running · ${o.jobs_queued} waiting</div></div>
      </div>
      ${o.hw_missing
        ? html`<div class="notice warn">${ic('warn')}<div class="grow">Hardware video encoding is set to ${o.hw_missing.toUpperCase()},
            but it was not found when Drivik started, so video shrink jobs fail. Pass the GPU to the container or change the setting.</div>
            <button class="btn text" @click=${() => this.go('/admin/settings')}>Settings</button></div>`
        : nothing}
      ${o.links_pending
        ? html`<div class="notice warn">${ic('link')}<div class="grow">${o.links_pending} ${o.links_pending === 1 ? 'link waits' : 'links wait'} for your approval.</div>
            <button class="btn text" @click=${() => this.go('/admin/links')}>Review</button></div>`
        : nothing}
      <h3 class="section-label">Security</h3>
      ${o.tls_self_signed
        ? html`<div class="notice warn">${ic('warn')}<div><b>Self-signed certificate.</b> Browsers show a warning until you trust it
            or set DRIVIK_TLS_CERT and DRIVIK_TLS_KEY to your own certificate.</div></div>`
        : html`<div class="notice ok">${ic('check')}<div>Serving HTTPS with your own certificate.</div></div>`}
      <div class="notice warn">${ic('lock')}<div><b>Password-only sign-in.</b> Two-factor sign-in is not available yet.
        Keep Drivik on your LAN or behind a VPN, and do not expose it directly to the internet.</div></div>
      <div class="notice ok">${ic('shield')}<div>Files are encrypted at rest. Drivik makes no outbound connections.</div></div>
      <div class="notice info">${ic('key')}<div>Back up <code>/config/master.key</code> together with the database and <code>/data</code>.
        Without the key, files cannot be decrypted.</div></div>
      <p class="muted small">Drivik ${o.version}</p>`;
  }

  private renderAccess() {
    const byItem = new Map<string, AccessRow[]>();
    for (const row of this.access) byItem.set(row.item_id, [...(byItem.get(row.item_id) ?? []), row]);
    const newShared = () =>
      this.nameDialog('New shared folder', 'Folder name', 'Team files', 'Create', async (name) => {
        const folder = await api<Item>('POST', '/folders', { parent_id: null, owner_id: this.me!.id, name });
        await this.load();
        this.shareDialog(folder);
      });
    return html`
      <div class="row mb">
        <span class="grow muted">${byItem.size} shared ${byItem.size === 1 ? 'item' : 'items'}. Open any user's drive from Users.</span>
        <button class="btn filled" @click=${newShared}>${ic('newfolder')} New shared folder</button>
      </div>
      ${!this.loading && !byItem.size ? html`<p class="muted">Nothing is shared between users yet.</p>` : nothing}
      ${byItem.size
        ? html`<div class="table-wrap"><table>
            <thead><tr><th>Item</th><th>Owner</th><th>People</th><th></th></tr></thead>
            <tbody>${[...byItem.values()].map((rows) => {
              const r = rows[0];
              const item = { id: r.item_id, name: r.item_name, kind: r.kind, owner_name: r.owner_name };
              return html`<tr>
                <td class="wrap"><div class="namecell">${itemIcon(item)}<span>${r.item_name}</span></div></td>
                <td class="muted">${r.owner_name}</td>
                <td class="wrap">${rows.map((g) => html`<span class="tag ${g.role === 'editor' ? 'pri' : ''}">${g.display_name} · ${g.role}</span> `)}</td>
                <td><div class="row end nowrap">
                  ${r.kind === 'folder' ? html`<button class="btn text" @click=${() => this.go(`/drive/${r.item_id}`)}>Open</button>` : nothing}
                  <button class="btn text" @click=${() => this.shareDialog(item)}>${ic('share')} Manage</button></div></td>
              </tr>`;
            })}</tbody></table></div>`
        : nothing}`;
  }

  private renderLinks() {
    const tab = (t: LinkTab, label: string) =>
      html`<button class=${this.linkTab === t ? 'on' : ''} aria-pressed=${this.linkTab === t} @click=${() => {
        this.linkTab = t;
        this.load();
      }}>${label}</button>`;
    const settings = (l: LinkView) => html`${ACCESS_LABEL[l.access]} · until ${dateTime(l.expires_at)}
      ${l.has_password ? ' · password' : ''}${l.max_downloads ? ` · ${l.downloads} of ${l.max_downloads} downloads` : l.downloads ? ` · ${l.downloads} downloads` : ''}`;
    const approve = (l: LinkView) => this.act(async () => {
      await api('POST', `/admin/links/${l.id}/approve`, { revision: l.revision });
      this.toast(`Approved the link to “${l.item_name}”.`);
      await this.load();
    });
    const reject = (l: LinkView) => this.openDialog(() => html`<h2>Reject the link to “${l.item_name}”?</h2>
      <form @submit=${(e: Event) => {
        const f = this.form(e);
        this.act(async () => {
          await api('POST', `/admin/links/${l.id}/reject`, { revision: l.revision, note: f.note });
          this.closeLayers();
          this.toast('Link rejected.');
          await this.load();
        });
      }}>
        <div class="field"><label for="rn">Reason, shown to ${l.created_by}</label>
          <textarea class="input" id="rn" name="note" required maxlength="500" rows="3"></textarea></div>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions"><button type="button" class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
          <button class="btn danger" ?disabled=${this.busy}>Reject</button></div>
      </form>`);
    const list = this.adminLinks;
    return html`
      <div class="row mb"><div class="group" role="group" aria-label="Link lists">
        ${tab('pending', 'Waiting')}${tab('active', 'Active')}${tab('history', 'History')}</div></div>
      ${!this.loading && !list.length ? html`<p class="muted">No links here.</p>` : nothing}
      ${this.linkTab === 'pending'
        ? list.map((l) => html`<div class="card-block">
            <h3>${itemIcon({ kind: l.item_kind, name: l.item_name })} ${l.item_name}</h3>
            <dl class="kv">
              <dt>Path</dt><dd>${l.owner_name}: ${l.path}</dd>
              <dt>Requested by</dt><dd>${l.created_by}, ${ago(l.created_at)}</dd>
              <dt>Reason</dt><dd>${l.reason}</dd>
              <dt>Settings</dt><dd>${settings(l)}</dd>
              <dt>Exposes</dt><dd>${l.access === 'file_drop' ? 'Nothing: visitors can only upload' : `${l.files} ${l.files === 1 ? 'file' : 'files'}, ${bytes(l.total_bytes)}`}</dd>
            </dl>
            <div class="actions">
              <button class="btn text" ?disabled=${this.busy} @click=${() => reject(l)}>Reject</button>
              <button class="btn filled" ?disabled=${this.busy} @click=${() => approve(l)}>${ic('check')} Approve</button>
            </div></div>`)
        : list.length
          ? html`<div class="table-wrap"><table>
              <thead><tr><th>Item</th><th>Status</th><th>Settings</th><th>Requested by</th><th>Reviewed by</th><th></th></tr></thead>
              <tbody>${list.map((l) => html`<tr>
                <td class="wrap"><div class="namecell">${itemIcon({ kind: l.item_kind, name: l.item_name })}<span>${l.item_name}</span></div>
                  <div class="muted small">${l.owner_name}</div></td>
                <td><span class="tag ${STATUS_TAG[l.status]}">${l.status}</span></td>
                <td class="wrap muted small">${settings(l)}</td>
                <td class="muted">${l.created_by}</td>
                <td class="muted">${l.reviewed_by ?? '—'}${l.self_approved ? html` <span class="tag warn">self-approved</span>` : nothing}
                  ${l.review_note ? html`<div class="small">${l.review_note}</div>` : nothing}</td>
                <td>${l.status === 'active'
                  ? html`<button class="btn text" @click=${() => this.confirm('Turn off this link?', 'Visitors can no longer use it.', 'Turn off', async () => {
                      await api('DELETE', `/links/${l.id}`);
                      await this.load();
                    })}>Turn off</button>`
                  : nothing}</td>
              </tr>`)}</tbody></table></div>`
          : nothing}`;
  }

  private renderJobs() {
    const tab = (t: 'active' | 'history', label: string) =>
      html`<button class=${this.jobTab === t ? 'on' : ''} aria-pressed=${this.jobTab === t} @click=${() => {
        this.jobTab = t;
        this.load();
      }}>${label}</button>`;
    const act = (j: JobView, what: 'cancel' | 'retry') => this.act(async () => {
      await api('POST', `/admin/jobs/${j.id}/${what}`);
      this.toast(what === 'cancel' ? `Cancelled shrinking “${j.item_name}”.` : `“${j.item_name}” is queued again.`);
      await this.load();
    });
    const status = (j: JobView) => {
      const cls = j.status === 'done' ? 'ok' : j.status === 'failed' ? 'err' : j.status === 'running' ? 'pri' : '';
      return html`<span class="tag ${cls}">${JOB_TAG[j.status]}${j.status === 'running' && j.progress ? ` ${j.progress}%` : ''}</span>`;
    };
    return html`
      <div class="group mb" role="group" aria-label="Job list">${tab('active', 'Running and waiting')}${tab('history', 'Finished')}</div>
      ${!this.loading && !this.jobs.length ? html`<p class="muted">No jobs here.</p>` : nothing}
      ${this.jobs.length
        ? html`<div class="table-wrap"><table>
            <thead><tr><th>File</th><th>Owner</th><th>Level</th><th>Status</th><th>Size</th><th>Asked</th><th></th></tr></thead>
            <tbody>${this.jobs.map((j) => html`<tr>
              <td class="wrap"><div class="namecell">${itemIcon({ kind: 'file', name: j.item_name })}<span>${j.item_name}</span></div>
                ${j.note && j.status !== 'running' ? html`<div class="small muted">${j.note}</div>` : nothing}</td>
              <td class="muted">${j.owner_name}</td>
              <td class="muted">${LEVEL_LABEL[j.level]}</td>
              <td>${status(j)}</td>
              <td class="muted nowrap">${j.output_size !== null
                ? `${bytes(j.original_size)} → ${bytes(j.output_size)} (${saved(j.original_size, j.output_size)}%)`
                : bytes(j.original_size)}</td>
              <td class="muted small">${j.requested_by ?? '—'}<br />${dateTime(j.created_at)}</td>
              <td><div class="row end nowrap">
                ${j.status === 'queued' || j.status === 'running' ? html`<button class="btn text" @click=${() => act(j, 'cancel')}>Cancel</button>` : nothing}
                ${j.status === 'failed' || j.status === 'cancelled' ? html`<button class="btn text" @click=${() => act(j, 'retry')}>Retry</button>` : nothing}
              </div></td>
            </tr>`)}</tbody></table></div>`
        : nothing}`;
  }

  private renderUsers() {
    return html`
      <div class="row mb">
        <span class="grow muted">${this.users.length} ${this.users.length === 1 ? 'account' : 'accounts'}</span>
        <button class="btn filled" @click=${() => this.addUser()}>${ic('personadd')} Add user</button>
      </div>
      <div class="table-wrap"><table>
        <thead><tr><th>User</th><th>Role</th><th>Status</th><th>Storage</th><th>Last active</th><th></th></tr></thead>
        <tbody>${this.users.map((u) => {
          const locked = u.locked_until && new Date(u.locked_until) > new Date();
          return html`<tr>
            <td><div class="namecell"><span class="avatar sm">${initials(u.display_name)}</span>
              <div><div>${u.display_name}${u.id === this.me!.id ? html` <span class="muted">(you)</span>` : nothing}</div>
              <div class="muted small">${u.username}</div></div></div></td>
            <td><span class="tag ${u.role === 'admin' ? 'pri' : ''}">${ROLE_LABEL[u.role]}</span></td>
            <td>${u.disabled
              ? html`<span class="tag err">Disabled</span>`
              : locked
                ? html`<span class="tag warn">Locked</span>`
                : u.must_change_password
                  ? html`<span class="tag warn">Must set password</span>`
                  : html`<span class="tag ok">Active</span>`}</td>
            <td class="muted">${bytes(u.used_bytes)} · ${u.files} files</td>
            <td class="muted">${ago(u.last_active)}</td>
            <td><button class="icon-btn" aria-label="Actions for ${u.username}" @click=${(e: Event) => this.openMenu(e, () => this.userMenu(u))}>${ic('more')}</button></td>
          </tr>`;
        })}</tbody>
      </table></div>`;
  }

  private userMenu(u: UserRow) {
    const self = u.id === this.me!.id;
    return html`
      <button role="menuitem" @click=${() => this.editUser(u)}>${ic('edit')} Edit</button>
      ${u.role !== 'readonly' || u.files > 0
        ? html`<button role="menuitem" @click=${() => this.go(u.id === this.me!.id ? '/drive' : `/drive?owner=${u.id}`)}>${ic('folder')} Open drive</button>`
        : nothing}
      <button role="menuitem" @click=${() => this.userSessions(u)}>${ic('devices')} Sessions</button>
      ${self ? nothing : html`<button role="menuitem" @click=${() => this.resetPassword(u)}>${ic('key')} Reset password</button>`}
      ${self
        ? nothing
        : html`<hr /><button role="menuitem" class=${u.disabled ? '' : 'danger'} @click=${() => this.act(async () => {
            this.closeLayers();
            await api('PATCH', `/admin/users/${u.id}`, { disabled: !u.disabled });
            this.toast(u.disabled ? `${u.display_name} can sign in again.` : `${u.display_name} is disabled and signed out.`);
            await this.load();
          })}>${ic(u.disabled ? 'check' : 'lock')} ${u.disabled ? 'Enable' : 'Disable'}</button>`}`;
  }

  private roleSelect(value: Role) {
    return html`<select class="input" id="role" name="role">
      ${(['user', 'readonly', 'admin'] as Role[]).map((r) => html`<option value=${r} ?selected=${r === value}>${ROLE_LABEL[r]}</option>`)}
    </select>`;
  }

  private shownPassword(title: string, who: string, password: string) {
    this.openDialog(() => html`<h2>${title}</h2>
      <p class="muted">Give this temporary password to <b>${who}</b>. It is shown only once. They must choose a new one when they sign in.</p>
      <div class="secret">${password}</div>
      <div class="actions">
        ${this.copyButton(password)}
        <button class="btn filled" @click=${() => this.closeLayers()}>Done</button>
      </div>`);
  }

  private copyButton(text: string) {
    return html`<button class="btn tonal" @click=${() => navigator.clipboard?.writeText(text).then(() => this.toast('Copied.'), () => this.toast('Copy failed. Select the text instead.', true))}>${ic('copy')} Copy</button>`;
  }

  private addUser() {
    let password = randomPassword();
    this.openDialog(() => html`<h2>Add user</h2>
      <form @submit=${(e: Event) => {
        const f = this.form(e);
        this.act(async () => {
          await api('POST', '/admin/users', { username: f.username.trim(), display_name: f.display_name.trim(), role: f.role, password: f.password });
          await this.load();
          this.shownPassword('User added', f.display_name.trim(), f.password);
        });
      }}>
        <div class="field"><label for="dn">Display name</label><input class="input" id="dn" name="display_name" required maxlength="64" autofocus /></div>
        <div class="field"><label for="un">Username</label>
          <input class="input" id="un" name="username" required minlength="3" maxlength="32" pattern="[a-z0-9._\\-]+" autocomplete="off"
            title="3 to 32 characters: a-z, 0-9, dot, dash, underscore" /></div>
        <div class="field"><label for="role">Role</label>${this.roleSelect('user')}</div>
        <div class="field"><label for="tp">Temporary password</label>
          <div class="row"><input class="input grow" id="tp" name="password" required minlength="12" .value=${password} autocomplete="off" />
            <button type="button" class="icon-btn" title="New password" aria-label="Generate another password"
              @click=${() => { password = randomPassword(); this.r(); }}>${ic('refresh')}</button></div></div>
        <p class="muted small">Admin: everything, including the admin portal. User: own drive. Read-only: browse and download only.</p>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions">
          <button type="button" class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
          <button class="btn filled" ?disabled=${this.busy}>Add user</button>
        </div>
      </form>`);
  }

  private editUser(u: UserRow) {
    this.openDialog(() => html`<h2>Edit ${u.username}</h2>
      <form @submit=${(e: Event) => {
        const f = this.form(e);
        this.act(async () => {
          await api('PATCH', `/admin/users/${u.id}`, { display_name: f.display_name.trim(), role: f.role });
          this.closeLayers();
          this.toast('Saved.');
          await this.load();
        });
      }}>
        <div class="field"><label for="dn">Display name</label><input class="input" id="dn" name="display_name" required maxlength="64" .value=${u.display_name} /></div>
        <div class="field"><label for="role">Role</label>${this.roleSelect(u.role)}</div>
        ${this.dialogError ? html`<p class="error-text" role="alert">${this.dialogError}</p>` : nothing}
        <div class="actions">
          <button type="button" class="btn text" @click=${() => this.closeLayers()}>Cancel</button>
          <button class="btn filled" ?disabled=${this.busy}>Save</button>
        </div>
      </form>`);
  }

  private resetPassword(u: UserRow) {
    this.confirm(`Reset password for ${u.display_name}?`, 'A new temporary password is created, all their devices are signed out and their app passwords stop working.', 'Reset password', async () => {
      const password = randomPassword();
      await api('POST', `/admin/users/${u.id}/password`, { password });
      await this.load();
      this.shownPassword('Password reset', u.display_name, password);
    });
  }

  private userSessions(u: UserRow) {
    this.sessionsDialog(
      `/admin/users/${u.id}/sessions`,
      html`<h2>${u.display_name}'s sessions</h2>`,
      () => nothing,
      `/admin/users/${u.id}/app-passwords`,
      (load) =>
        u.id !== this.me!.id
          ? html`<button class="btn danger" ?disabled=${this.busy} @click=${() => this.act(async () => {
              await api('POST', `/admin/users/${u.id}/sessions/revoke`);
              this.toast(`${u.display_name} was signed out everywhere.`);
              await load();
            })}>Sign out everywhere</button>`
          : nothing,
    );
  }

  private auditQuery(before?: number): string {
    const f = this.auditFilter;
    const p = new URLSearchParams();
    if (f.actor.trim()) p.set('actor', f.actor.trim());
    if (f.action) p.set('action', f.action);
    if (f.result) p.set('result', f.result);
    if (f.from) p.set('from', new Date(`${f.from}T00:00:00`).toISOString());
    if (f.to) {
      const end = new Date(`${f.to}T00:00:00`);
      end.setDate(end.getDate() + 1);
      p.set('to', end.toISOString());
    }
    if (before !== undefined) p.set('before', String(before));
    return p.toString();
  }

  private async loadAudit(more: boolean) {
    const limit = 100;
    const before = more ? this.audit[this.audit.length - 1]?.id : undefined;
    const qs = this.auditQuery(before);
    const v = this.view;
    const rows = await api<AuditRow[]>('GET', `/admin/audit?${qs}${qs ? '&' : ''}limit=${limit}`);
    if (this.view !== v) return;
    this.audit = more ? [...this.audit, ...rows] : rows;
    this.auditMore = rows.length === limit;
  }

  private renderAudit() {
    const f = this.auditFilter;
    const apply = (e: Event) => {
      const v = this.form(e);
      this.auditFilter = { actor: v.actor, action: v.action, result: v.result, from: v.from, to: v.to };
      this.load();
    };
    const qs = this.auditQuery();
    return html`
      <form class="row filters" @submit=${apply}>
        <div class="field"><label for="a-actor">Actor</label><input class="input sm" id="a-actor" name="actor" placeholder="username" .value=${f.actor} /></div>
        <div class="field"><label for="a-action">Action</label>
          <select class="input sm" id="a-action" name="action">
            ${[
              ['', 'All actions'], ['sign_', 'Sign-in and sign-out'], ['account.', 'Lockouts'], ['session.', 'Sessions'], ['app_password.', 'App passwords'],
              ['password.', 'Password changes'], ['user.', 'User management'], ['admin.access', 'Admin access'],
              ['file.', 'Files'], ['folder.', 'Folders'], ['item.', 'Items'], ['trash.', 'Trash'], ['version.', 'Earlier versions'],
              ['share.', 'Sharing'], ['link.', 'Share links'], ['shrink.', 'Shrinking'], ['job.', 'Shrink jobs'],
              ['settings.', 'Settings'], ['audit.', 'Audit exports'], ['setup', 'Setup'],
            ].map(
              ([v, label]) => html`<option value=${v} ?selected=${f.action === v}>${label}</option>`,
            )}
          </select></div>
        <div class="field"><label for="a-result">Result</label>
          <select class="input sm" id="a-result" name="result">
            ${[['', 'Any'], ['ok', 'OK'], ['denied', 'Denied']].map(([v, label]) => html`<option value=${v} ?selected=${f.result === v}>${label}</option>`)}
          </select></div>
        <div class="field"><label for="a-from">From</label><input class="input sm" id="a-from" type="date" name="from" .value=${f.from} /></div>
        <div class="field"><label for="a-to">To</label><input class="input sm" id="a-to" type="date" name="to" .value=${f.to} /></div>
        <div class="row field-gap">
          <button class="btn tonal">Filter</button>
          <a class="btn outlined" href="/api/v1/admin/audit.csv${qs ? `?${qs}` : ''}" download>${ic('download')} CSV</a>
        </div>
      </form>
      ${!this.loading && !this.audit.length ? html`<p class="muted">No events match.</p>` : nothing}
      ${this.audit.length
        ? html`<div class="table-wrap"><table>
            <thead><tr><th>When</th><th>Actor</th><th>Action</th><th>Target</th><th>Result</th><th>IP</th></tr></thead>
            <tbody>${this.audit.map(
              (a) => html`<tr class="click" tabindex="0" @click=${() => this.auditDetails(a)} @keydown=${(e: KeyboardEvent) => e.key === 'Enter' && this.auditDetails(a)}>
                <td class="muted">${dateTime(a.at)}</td>
                <td>${a.actor}</td>
                <td><code>${a.action}</code></td>
                <td class="wrap">${a.target}</td>
                <td><span class="tag ${a.result === 'ok' ? 'ok' : 'err'}">${a.result}</span></td>
                <td class="muted">${a.ip ?? ''}</td>
              </tr>`,
            )}</tbody></table></div>`
        : nothing}
      ${this.auditMore
        ? html`<div class="row center mt">
            <button class="btn tonal" ?disabled=${this.loading} @click=${() => this.act(async () => this.loadAudit(true))}>Load more</button></div>`
        : nothing}`;
  }

  private auditDetails(a: AuditRow) {
    this.openDialog(() => html`<h2>Event #${a.id}</h2>
      <dl class="kv">
        <dt>When</dt><dd>${dateTime(a.at)}</dd>
        <dt>Actor</dt><dd>${a.actor}</dd>
        <dt>Action</dt><dd><code>${a.action}</code></dd>
        <dt>Target</dt><dd>${a.target}</dd>
        <dt>Result</dt><dd>${a.result}</dd>
        <dt>IP</dt><dd>${a.ip ?? '—'}</dd>
        <dt>Device</dt><dd>${a.user_agent ? device(a.user_agent) : '—'}</dd>
      </dl>
      <div class="secret json">${JSON.stringify(a.details, null, 2)}</div>
      <div class="actions"><button class="btn filled" @click=${() => this.closeLayers()}>Close</button></div>`);
  }

  private renderSettings() {
    const s = this.settings;
    if (!s) return nothing;
    const save = (e: Event) => {
      const f = this.form(e);
      const next: Settings = {
        trash_days: Number(f.trash_days),
        audit_days: Number(f.audit_days),
        session_idle_hours: Number(f.session_idle_hours),
        link_max_days: Number(f.link_max_days),
        link_password_required: f.link_password_required === 'on',
        shrink_enabled: f.shrink_enabled === 'on',
        shrink_default_level: f.shrink_default_level as Level,
        original_policy: f.original_policy as Settings['original_policy'],
        original_keep_days: Number(f.original_keep_days),
        strip_metadata: f.strip_metadata === 'on',
        shrink_generic_zstd: f.shrink_generic_zstd === 'on',
        shrink_workers: Number(f.shrink_workers),
        hw_accel: f.hw_accel,
        webdav_enabled: f.webdav_enabled === 'on',
        version_keep_days: Number(f.version_keep_days),
        version_keep_count: Number(f.version_keep_count),
      };
      const put = async () => {
        this.settings = await api<Settings>('PUT', '/admin/settings', next);
        this.shrinkOptions = { enabled: next.shrink_enabled, default_level: next.shrink_default_level };
        this.toast('Settings saved.');
      };
      if (next.version_keep_days < s.version_keep_days || next.version_keep_count < s.version_keep_count) {
        this.confirm('Lower the limit for earlier versions?', next.version_keep_days
          ? 'Earlier versions of all files that are past the new limits are deleted within minutes. This cannot be undone.'
          : 'The earlier versions of all files are deleted within minutes, and no new ones are kept. This cannot be undone.', 'Lower the limit', put);
      } else this.act(put);
    };
    const row = (name: 'trash_days' | 'audit_days' | 'session_idle_hours' | 'link_max_days' | 'original_keep_days' | 'shrink_workers' | 'version_keep_days' | 'version_keep_count', title: string, help: string, min: number, max: number, unit: string) =>
      html`<div class="setting"><div class="txt"><b>${title}</b><span class="muted small">${help}</span></div>
        <input class="input sm" type="number" name=${name} min=${min} max=${max} required .value=${String(s[name])} aria-label=${title} />
        <span class="muted">${unit}</span></div>`;
    return html`<form class="narrow" @submit=${save}>
      <div class="card-block">
        <h3>${ic('trash')} Retention</h3>
        ${row('trash_days', 'Keep trash for', 'Items in trash are deleted forever after this many days. 1 to 365.', 1, 365, 'days')}
        ${row('version_keep_days', 'Keep earlier versions for', 'When a file is replaced, its earlier content is kept this long. 0 turns this off and deletes the earlier versions there are. 0 to 365.', 0, 365, 'days')}
        ${row('version_keep_count', 'Earlier versions per file', 'When a file has more, the oldest are deleted. 1 to 100.', 1, 100, 'versions')}
        ${row('audit_days', 'Keep audit log for', 'Older audit events are removed. 30 to 3650.', 30, 3650, 'days')}
      </div>
      <div class="card-block">
        <h3>${ic('lock')} Sessions</h3>
        ${row('session_idle_hours', 'Sign out after inactivity', 'Sessions end after this many idle hours, and after 7 days in any case. 1 to 168.', 1, 168, 'hours')}
      </div>
      <div class="card-block">
        <h3>${ic('storage')} Network drive</h3>
        <label class="setting"><div class="txt"><b>Allow WebDAV</b>
          <span class="muted small">People can open their files as a network drive at ${location.origin}/dav, with an app password for each device.</span></div>
          <input type="checkbox" name="webdav_enabled" ?checked=${s.webdav_enabled} /></label>
      </div>
      <div class="card-block">
        <h3>${ic('link')} Share links</h3>
        ${row('link_max_days', 'Longest link expiry', 'People cannot ask for links that last longer. 1 to 365.', 1, 365, 'days')}
        <label class="setting"><div class="txt"><b>Require a password</b>
          <span class="muted small">Every new or changed link must have a password.</span></div>
          <input type="checkbox" name="link_password_required" ?checked=${s.link_password_required} /></label>
      </div>
      <div class="card-block">
        <h3>${ic('compress')} Shrinking</h3>
        <label class="setting"><div class="txt"><b>Allow shrinking</b>
          <span class="muted small">Users can shrink files when uploading or from a file's menu.</span></div>
          <input type="checkbox" name="shrink_enabled" ?checked=${s.shrink_enabled} /></label>
        <div class="setting"><div class="txt"><b>Default level</b>
          <span class="muted small">Low keeps full quality for most files. Medium and above make photos, videos and PDFs smaller by lowering their quality a little.</span></div>
          <select class="input sm" name="shrink_default_level" aria-label="Default level">
            ${LEVELS.map((l) => html`<option value=${l} ?selected=${s.shrink_default_level === l}>${LEVEL_LABEL[l]}</option>`)}
          </select></div>
        <div class="setting"><div class="txt"><b>Originals</b>
          <span class="muted small">What happens to a file's original once its shrunk copy is ready.</span></div>
          <select class="input sm" name="original_policy" aria-label="Originals">
            <option value="keep_days" ?selected=${s.original_policy === 'keep_days'}>Keep for a while</option>
            <option value="keep" ?selected=${s.original_policy === 'keep'}>Keep</option>
            <option value="replace" ?selected=${s.original_policy === 'replace'}>Delete</option>
          </select></div>
        ${row('original_keep_days', 'Keep originals for', 'Used with "Keep for a while". 1 to 365.', 1, 365, 'days')}
        <label class="setting"><div class="txt"><b>Remove metadata</b>
          <span class="muted small">Removes location, camera and author details from photos, videos and PDFs while shrinking.</span></div>
          <input type="checkbox" name="strip_metadata" ?checked=${s.strip_metadata} /></label>
        <label class="setting"><div class="txt"><b>Shrink other files into .zst</b>
          <span class="muted small">Files without a dedicated shrinker become .zst archives, which people must unpack to open.</span></div>
          <input type="checkbox" name="shrink_generic_zstd" ?checked=${s.shrink_generic_zstd} /></label>
        ${row('shrink_workers', 'Files at a time', 'How many files are shrunk at once. Video uses many CPU cores. 1 to 6.', 1, 6, 'files')}
        <div class="setting"><div class="txt"><b>Hardware video encoding</b>
          <span class="muted small">Only encoders found when Drivik started can be chosen.</span></div>
          <select class="input sm" name="hw_accel" aria-label="Hardware video encoding">
            <option value="off" ?selected=${s.hw_accel === 'off'}>Off</option>
            ${(s.hw_detected ?? []).map((h) => html`<option value=${h} ?selected=${s.hw_accel === h}>${h.toUpperCase()}</option>`)}
            ${s.hw_accel !== 'off' && !(s.hw_detected ?? []).includes(s.hw_accel)
              ? html`<option value=${s.hw_accel} selected>${s.hw_accel.toUpperCase()} (not found)</option>`
              : nothing}
          </select></div>
      </div>
      <div class="row end">
        <button class="btn filled" ?disabled=${this.busy}>Save settings</button>
      </div>
    </form>`;
  }
}

customElements.define('drivik-app', DrivikApp);
