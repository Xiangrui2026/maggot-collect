import { Injectable, signal } from "@angular/core";
export type User = { name: string; admin: boolean; strong: boolean };
export type Session = { user: User | null; dev: boolean; ai: boolean };
export type Draft = { title: string; content: string; output: string };
export type Block = {
  markdown?: string;
  name: string;
  kind: "text" | "radio" | "check" | "rich" | "file";
  options: string[];
  required: boolean;
  hint?: string;
};
export type Plan = {
  blocks: Block[];
  tables: { path: string; columns: string[] }[];
  files: Record<string, string>;
  report: string | null;
  bundle: string | null;
  ai: { columns: string[]; prompt: string } | null;
  groups: { fields: string[]; path: string; combined: boolean }[];
  transformations: {
    sources: string[];
    targets: string[];
    prompt: string;
    literal: boolean;
  }[];
};
export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
    super(message);
  }
}
export async function call<T>(
  path: string,
  body?: unknown,
  method = body === undefined ? "GET" : "POST",
  progress?: (label: string) => void,
): Promise<T> {
  const res = await fetch("/api/" + path, {
    method,
    headers: {
      "X-Collect": "1",
      ...(progress ? { Accept: "text/event-stream" } : {}),
      ...(body === undefined ? {} : { "Content-Type": "application/json" }),
    },
    body: JSON.stringify(body),
  });
  if (
    progress &&
    res.ok &&
    res.body &&
    res.headers.get("content-type")?.startsWith("text/event-stream")
  ) {
    return await liveResult<T>(res.body, progress);
  }
  const data = await res.json().catch(() => null);
  if (!res.ok || data === null)
    throw new ApiError(
      data?.error ||
        (
          {
            413: "内容超过大小限制",
            429: "请求过于频繁，请稍后重试",
            401: "请重新登录",
          } as Record<number, string>
        )[res.status] ||
        "请求失败，请检查输入或稍后重试",
      res.status,
    );
  return data as T;
}
export function message(e: unknown) {
  return e instanceof ApiError ? e.message : "网络异常，请检查网络后重试";
}
export function size(n: number) {
  return n >= 1048576
    ? (n / 1048576).toFixed(1) + " MB"
    : n >= 1024
      ? Math.ceil(n / 1024) + " KB"
      : n + " B";
}
export function shareLink(id: string) {
  return location.origin + "/f/" + id;
}
export function login(next = location.pathname, strong = false) {
  location.assign(
    "/api/login?next=" + encodeURIComponent(next) + "&strong=" + strong,
  );
}
@Injectable({ providedIn: "root" })
export class Site {
  profile = signal<Session>({ user: null, dev: false, ai: false });
  loaded = signal(false);
  toast = signal("");
  private timer?: number;
  ready = this.refresh();
  async refresh() {
    try {
      this.profile.set(await call<Session>("me"));
    } catch (e) {
      this.notice(message(e));
    } finally {
      this.loaded.set(true);
    }
  }
  notice(t: string) {
    window.clearTimeout(this.timer);
    this.toast.set(t);
    this.timer = window.setTimeout(() => this.toast.set(""), 3500);
  }
  async copy(s: string) {
    try {
      await navigator.clipboard.writeText(s);
      this.notice("已复制到剪贴板");
    } catch {
      window.prompt("请手动复制", s);
    }
  }
  login = login;
}

// Only the final validated result is applied. Never retry a dropped POST.
async function liveResult<T>(
  body: ReadableStream<Uint8Array>,
  progress: (label: string) => void,
): Promise<T> {
  const reader = body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let pending = "";
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done)
        throw new ApiError("连接中断，未收到完整结果，原内容已保留", 502);
      pending += decoder.decode(next.value, { stream: true });
      if (pending.length > 1024 * 1024) throw new ApiError("模型响应过大", 502);
      let end: RegExpExecArray | null;
      while ((end = /\r?\n\r?\n/.exec(pending))) {
        const data = pending
          .slice(0, end.index)
          .split(/\r?\n/)
          .filter((s) => s.startsWith("data:"))
          .map((s) => s.slice(5))
          .join("\n");
        pending = pending.slice(end.index + end[0].length);
        if (!data) continue;
        const event = JSON.parse(data);
        if (event.error) throw new ApiError(event.error, event.status || 502);
        if (event.phase)
          progress(
            event.phase + (event.bytes ? " · " + event.bytes + " 字节" : ""),
          );
        if (event.result !== undefined) return event.result as T;
      }
    }
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
}
