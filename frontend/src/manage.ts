import { Component, OnInit, OnDestroy, inject } from "@angular/core";
import { FormsModule } from "@angular/forms";
import { RouterLink, Router, ActivatedRoute } from "@angular/router";
import { DatePipe, KeyValuePipe } from "@angular/common";
import { Icon } from "./icon";
import { Site, call, message, shareLink, size, Draft } from "./api";
import { draftKey } from "./templates";

interface Job {
  id: string;
  state: string;
  note: string;
  progress: number;
  bytes: number;
}
interface Row extends Job {
  seq: number;
  submitted: number;
}
interface Bundle extends Job {
  created: number;
  upto: number;
  stale: boolean;
}
interface Status {
  title: string;
  active: boolean;
  protected: boolean;
  rows: Row[];
  exports: Bundle[];
  targets: string[];
  ai: string[];
}
type Detail = {
  seq: number;
  answers: Record<string, string>;
  derived: Record<string, string>;
  evidence: Record<
    string,
    { source: string; review: boolean; options: string[] }
  >;
};

@Component({
  selector: "mc-manage",
  imports: [RouterLink, Icon, FormsModule, DatePipe, KeyValuePipe],
  templateUrl: "manage.html",
})
export class Manage implements OnInit, OnDestroy {
  router = inject(Router);
  id = inject(ActivatedRoute).snapshot.paramMap.get("id")!;
  site = inject(Site);
  status?: Status;
  error = "";
  actionError = "";
  dialog = "";
  pending = false;
  size = size;
  password = "";
  prompt = "";
  skipAI = false;
  layout?: string;
  originalLayout = "";
  instructions = "";
  proposed?: { layout: string; explanation: string };
  planning = false;
  aiPhase = "";
  private requestID = 0;
  close = true;
  expected = 0;
  checkName = "";
  filter = "全部";
  page = 0;
  timer?: number;
  version = 0;
  destroyed = false;
  labels: Record<string, string> = {
    queued: "排队中",
    running: "处理中",
    failed: "失败",
    done: "已完成",
    review: "待核对",
    retired: "已替换",
  };
  row?: Row;
  detail?: Detail;
  source?: Draft;
  get link() {
    return shareLink(this.id);
  }
  get done() {
    return this.status?.rows.filter((r) => r.state === "done").length || 0;
  }
  get issues() {
    return (
      this.status?.rows.filter((r) => ["review", "failed"].includes(r.state))
        .length || 0
    );
  }
  get current() {
    return this.status?.exports[0];
  }
  get available() {
    return this.status?.exports.find((b) => b.state === "done");
  }
  get exporting() {
    return this.current && ["queued", "running"].includes(this.current.state);
  }
  get filtered() {
    return (
      this.status?.rows.filter(
        (r) =>
          this.filter === "全部" ||
          (this.filter === "需处理"
            ? ["review", "failed"].includes(r.state)
            : this.filter === "已完成"
              ? r.state === "done"
              : ["running", "queued"].includes(r.state)),
      ) || []
    );
  }
  get visible() {
    return this.filtered.slice(this.page * 25, this.page * 25 + 25);
  }
  async ngOnInit() {
    await this.site.ready;
    if (this.site.profile().user) await this.refresh();
  }
  ngOnDestroy() {
    this.destroyed = true;
    clearTimeout(this.timer);
  }
  async refresh() {
    if (this.destroyed) return;
    const version = ++this.version;
    clearTimeout(this.timer);
    try {
      const data = await call<Status>("forms/" + this.id + "/status");
      if (version !== this.version) return;
      this.status = data;
      this.error = "";
      if (this.page * 25 >= this.filtered.length) this.page = 0;
    } catch (e) {
      this.error = message(e);
    } finally {
      if (!this.destroyed && version === this.version)
        this.timer = window.setTimeout(
          () => this.refresh(),
          this.exporting ||
            this.status?.rows.some((r) =>
              ["queued", "running"].includes(r.state),
            )
            ? 1500
            : 6500,
        );
    }
  }
  show(what: string) {
    this.actionError = "";
    this.dialog = what;
    this.password = "";
    this.prompt = "";
    this.skipAI = !this.site.profile().ai;
    this.layout = undefined;
    this.originalLayout = "";
    this.instructions = "";
    this.planning = false;
    this.proposed = undefined;
    this.requestID++;
    this.checkName = "";
    this.close = true;
    this.expected = this.status?.rows.length || 0;
  }
  async act(action: () => Promise<unknown>, msg: string) {
    if (this.pending) return;
    this.pending = true;
    this.actionError = "";
    try {
      await action();
      this.dialog = "";
      this.site.notice(msg);
      await this.refresh();
    } catch (e) {
      this.actionError = message(e);
      if (!this.dialog) this.site.notice(this.actionError);
    } finally {
      this.pending = false;
    }
  }
  update(active: boolean, password?: string) {
    this.act(
      () => call("forms/" + this.id, { active, password }, "PATCH"),
      password === undefined
        ? active
          ? "已恢复收集"
          : "已暂停收集"
        : password
          ? "填写密码已设置"
          : "已取消密码",
    );
  }
  async inspect(row: Row) {
    this.row = row;
    this.detail = undefined;
    this.show("detail");
    try {
      const d = await call<Detail>("responses/" + row.id);
      if (row.id === this.row?.id && this.dialog === "detail") this.detail = d;
    } catch (e) {
      this.actionError = message(e);
    }
  }
  edit(retry: boolean) {
    this.act(
      () =>
        call(
          "responses/" + this.row!.id,
          retry ? {} : { values: this.detail!.derived },
          "PATCH",
        ),
      retry ? "已重新排队" : "已保存核对结果",
    );
  }
  async adjust(useModel = false) {
    if (this.planning || this.pending) return;
    this.actionError = "";
    this.planning = true;
    this.aiPhase = "";
    const id = ++this.requestID;
    try {
      if (useModel) {
        this.aiPhase = "等待模型响应";
        const suggestion = await call<{ layout: string; explanation: string }>(
          "forms/" + this.id + "/suggest-layout",
          { layout: this.layout, instruction: this.instructions.trim() },
          "POST",
          (label) => {
            if (this.requestID === id) this.aiPhase = label;
          },
        );
        if (this.requestID === id) this.proposed = suggestion;
      } else {
        const source = await call<{ layout: string }>("forms/" + this.id);
        if (this.requestID === id)
          this.originalLayout = this.layout = source.layout;
      }
    } catch (e) {
      if (this.requestID === id) this.actionError = message(e);
    } finally {
      if (this.requestID === id) this.planning = false;
    }
  }
  acceptLayout() {
    if (!this.proposed) return;
    this.layout = this.proposed.layout;
    this.proposed = undefined;
    this.instructions = "";
  }
  generate() {
    if (this.instructions.trim()) {
      this.actionError = "请先生成并应用打包建议，或清空尚未使用的要求。";
      return;
    }
    this.act(
      () =>
        call("forms/" + this.id + "/generate", {
          prompt: this.skipAI ? "" : this.prompt,
          skip_ai: this.skipAI,
          layout: this.layout === this.originalLayout ? undefined : this.layout,
          close: this.close,
          expected: this.expected,
        }),
      "已开始生成结果包",
    );
  }
  async view() {
    this.source = undefined;
    this.show("source");
    try {
      this.source = await call<Draft>("forms/" + this.id);
    } catch (e) {
      this.actionError = message(e);
    }
  }
  fork() {
    if (
      sessionStorage.getItem(draftKey) &&
      !confirm("使用这份模板会替换当前标签页未发布的草稿。确认继续？")
    )
      return;
    sessionStorage.setItem(draftKey, JSON.stringify(this.source));
    this.router.navigateByUrl("/");
  }
  async remove() {
    if (this.pending || this.checkName !== this.status?.title) return;
    this.pending = true;
    try {
      await call("forms/" + this.id, undefined, "DELETE");
      this.site.notice("收集器已删除");
      this.router.navigateByUrl("/mine");
    } catch (e) {
      this.actionError = message(e);
    } finally {
      this.pending = false;
    }
  }
}
