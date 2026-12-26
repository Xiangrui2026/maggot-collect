import {
  Component,
  Input,
  Output,
  EventEmitter,
  OnChanges,
  ViewChild,
  ElementRef,
  inject,
  OnInit,
  OnDestroy,
} from "@angular/core";
import { FormsModule } from "@angular/forms";
import { RouterLink, Router, ActivatedRoute } from "@angular/router";
import { Icon } from "./icon";
import { Fields } from "./fields";
import { call, login, message, shareLink, Site, Plan, Draft } from "./api";
import { samples, blank, draftKey } from "./templates";

@Component({
  selector: "mc-code",
  template: ` <div class="code-wrap">
    <pre
      aria-hidden="true"
      #paint
    >@for(part of parts;track $index){<span [class]="part.cls">{{part.text}}</span>}<br></pre>
    <textarea
      #box
      [id]="field"
      spellcheck="false"
      autocapitalize="off"
      [attr.aria-label]="label"
      [placeholder]="hint"
      [value]="value"
      (input)="input(box.value)"
      (scroll)="
        paint.scrollTop = box.scrollTop; paint.scrollLeft = box.scrollLeft
      "
    ></textarea>
  </div>`,
})
export class Code implements OnChanges {
  @Input() value = "";
  @Input() field = "";
  @Input() label = "";
  @Input() hint = "";
  @Output() valueChange = new EventEmitter<string>();
  parts: { text: string; cls: string }[] = [];
  @ViewChild("box") box!: ElementRef<HTMLTextAreaElement>;
  input(text: string) {
    this.value = text;
    this.paint();
    this.valueChange.emit(text);
  }
  ngOnChanges() {
    this.paint();
  }
  paint() {
    this.parts = this.value
      .split(/(\[[^\]\n]+\]|\{[^}\n]+\}|^- |^#+ .*|\*|\|)/gm)
      .map((text, i) => ({
        text,
        cls:
          i % 2
            ? text.startsWith("[")
              ? "syntax-type"
              : text.startsWith("{")
                ? "syntax-var"
                : text === "*"
                  ? "syntax-required"
                  : "syntax-bullet"
            : "",
      }));
  }
  add(text: string) {
    const box = this.box.nativeElement;
    const start = box.selectionStart || this.value.length;
    const end = this.value.indexOf("\n", start);
    const pos = end === -1 ? this.value.length : end;
    const prefix = pos && this.value[pos - 1] !== "\n" ? "\n" : "";
    const insert = prefix + text;
    box.setRangeText(insert, pos, pos, "end");
    box.focus();
    this.input(box.value);
    setTimeout(() => {
      if (end === -1) box.scrollTop = box.scrollHeight;
    });
  }
}
@Component({
  selector: "mc-editor",
  imports: [FormsModule, RouterLink, Icon, Fields, Code],
  templateUrl: "editor.html",
})
export class EditorPage implements OnInit, OnDestroy {
  site = inject(Site);
  route = inject(ActivatedRoute);
  router = inject(Router);
  d: Draft = { ...samples[0] };
  templates = [...samples, { ...blank, title: "空白收集器" }];
  @ViewChild("contentBox") contentBox!: Code;
  @ViewChild("outputBox") outputBox!: Code;
  types = [
    ["文本框", "- 短文本 [文本]*"],
    ["单选", "- 单选题 [单选]* 选项一 | 选项二"],
    ["多选", "- 多选题 [多选] 选项一 | 选项二"],
    ["富文本", "- 详细说明 [富文本]"],
    ["文件上传", "- 附件 [文件]*"],
  ];
  rules = [
    ["Excel 表格", "- 表格：结果.xlsx"],
    ["CSV 表格", "- 表格：名单.csv"],
    ["文件重命名", "- 文件：{编号}/{原名}"],
    ["独立答卷", "- 答卷：答卷/{编号}.md"],
    ["按份分包", "- 分包：资料/{编号}.zip"],
    ["按字段打包", "- 分包[字段一,字段二]：{编号}.zip"],
    ["跨答卷合包", "- 合包[附件]：{类别}.zip"],
    ["从原文提取", "- 提取[附件]：姓名,学号 | 从文件名中提取姓名和学号"],
    ["AI 派生列", "- 派生[建议]：主题 | 概括为一个主题"],
    ["智能汇总", "- 智能汇总：建议 | 归纳共性问题"],
  ];
  password = "";
  show = false;
  saved = false;
  popup = "";
  pane = "form";
  compact = false;
  mobile = false;
  published = "";
  protectedForm = false;
  busy = false;
  plan?: Plan;
  error = "";
  notice = "";
  instruction = "";
  suggestion?: Draft & { fields: string[]; explanation: string };
  history: string[] = [];
  previous?: Draft;
  includeDraft = false;
  aiStart(fromEditor = true) {
    this.popup = "ai";
    this.aiError = "";
    if (!this.suggestion && !this.instruction.trim()) {
      this.includeDraft = fromEditor || this.saved;
    }
  }
  resetChat() {
    this.history = [];
    this.suggestion = undefined;
    this.aiError = "";
    this.instruction = "";
  }
  undo() {
    if (this.previous) {
      this.d = this.previous;
      this.previous = undefined;
      this.changed();
    }
  }
  generating = false;
  aiPhase = "";
  aiError = "";
  private timer?: number;
  private version = 0;
  ngOnInit() {
    if (this.route.snapshot.queryParamMap.has("resetPassword"))
      this.notice =
        "登录成功。密码未保存在草稿中，请重新设置，留空将允许持链接填写。";
    try {
      const s = sessionStorage.getItem(draftKey);
      if (s) {
        this.d = JSON.parse(s);
        this.saved = true;
      }
    } catch {}
    if (this.route.snapshot.queryParamMap.get("login") === "failed")
      this.notice = "IAM 登录未完成，请重新登录。";
    if (this.route.snapshot.queryParamMap.has("ai")) {
      this.aiStart();
      this.includeDraft = sessionStorage.getItem("mc-ai-draft") !== "0";
      sessionStorage.removeItem("mc-ai-draft");
      this.instruction =
        sessionStorage.getItem("mc-ai-intent") || this.instruction;
      sessionStorage.removeItem("mc-ai-intent");
    }
    this.check();
  }
  ngOnDestroy() {
    window.clearTimeout(this.timer);
    this.version++;
  }
  persist() {
    try {
      sessionStorage.setItem(draftKey, JSON.stringify(this.d));
      this.saved = true;
    } catch {
      this.saved = false;
    }
  }
  changed() {
    this.persist();
    this.notice = "";
    window.clearTimeout(this.timer);
    this.version++;
    this.timer = window.setTimeout(() => this.check(), 220);
  }
  async check() {
    const v = ++this.version;
    try {
      const plan = await call<Plan>("preview", {
        content: this.d.content,
        output: this.d.output,
      });
      if (v === this.version) {
        this.plan = plan;
        this.error = "";
      }
    } catch (e) {
      if (v === this.version) {
        this.error = message(e);
        this.plan = undefined;
      }
    }
  }
  select(i: number) {
    this.previous = { ...this.d };
    this.resetChat();
    this.d = { ...(samples[i] || blank) };
    this.password = "";
    this.popup = "";
    this.pane = "form";
    this.changed();
  }
  pop(s: string) {
    this.popup = this.popup === s ? "" : s;
  }
  get out() {
    const p = this.plan;
    if (!p) return [];
    return [
      { icon: "file", path: "收集统计.md", desc: "提交数量、填写率和选项分布" },
      ...p.tables.map((t) => ({
        icon: "table",
        path: t.path,
        desc: t.columns.join(" · "),
      })),
      ...p.transformations.map((t) => ({
        icon: "spark",
        path: t.targets.join("、"),
        desc:
          (t.literal ? "提取自 " : "派生自 ") +
          t.sources.join("、") +
          " · " +
          t.prompt,
      })),
      ...Object.entries(p.files).map(([k, v]) => ({
        icon: "folder",
        path: v,
        desc: k || "默认附件路径",
      })),
      ...(p.report
        ? [{ icon: "file", path: p.report, desc: "每份答卷保留富文本格式" }]
        : []),
      ...(p.bundle
        ? [{ icon: "box", path: p.bundle, desc: "每份答卷独立打包" }]
        : []),
      ...p.groups.map((g) => ({
        icon: "box",
        path: g.path,
        desc:
          (g.combined ? "跨答卷合包 · " : "每份分包 · ") + g.fields.join("、"),
      })),
      ...(p.ai
        ? [{ icon: "spark", path: "智能汇总.txt", desc: p.ai.prompt }]
        : []),
    ];
  }
  get needsAI() {
    return (
      !!this.plan?.ai ||
      this.plan?.transformations.some(
        (r) => !r.literal || !r.prompt.startsWith("模板 "),
      )
    );
  }
  get link() {
    return shareLink(this.published);
  }
  async publish() {
    this.persist();
    this.popup = "";
    this.mobile = false;
    if (!this.site.profile().user) {
      login(this.password ? "/?resetPassword=1" : "/");
      return;
    }
    this.busy = true;
    this.notice = "";
    try {
      await this.check();
      if (this.error) {
        this.aiStart();
        return;
      }
      if (!this.d.title.trim()) {
        document.getElementById("title")?.focus();
        this.notice = "请填写收集标题";
        return;
      }
      if (this.password && this.password.trim().length < 4) {
        document.getElementById("password")?.focus();
        this.notice = "请设置至少 4 个字符的填写密码";
        return;
      }
      const result = await call<{ id: string }>("forms", {
        ...this.d,
        password: this.password,
      });
      this.published = result.id;
      this.protectedForm = !!this.password;
      this.password = "";
      sessionStorage.removeItem(draftKey);
      this.saved = false;
    } catch (e) {
      this.notice = message(e);
    } finally {
      this.busy = false;
    }
  }
  async suggest() {
    if (!this.site.profile().user) {
      this.persist();
      sessionStorage.setItem("mc-ai-intent", this.instruction);
      sessionStorage.setItem("mc-ai-draft", this.includeDraft ? "1" : "0");
      login("/?ai=1");
      return;
    }
    this.generating = true;
    this.aiPhase = "等待模型响应";
    this.aiError = "";
    try {
      const { title, content, output } =
        this.suggestion || (this.includeDraft ? this.d : blank);
      const request =
        this.instruction.trim() ||
        "请根据收集内容和输出内容里的描述整理表单，保留给填写者的说明，检查打包和汇总要求。";
      this.suggestion = await call(
        "suggest",
        {
          title,
          content,
          output,
          instruction: request,
          history: this.history.slice(-6),
        },
        "POST",
        (label) => (this.aiPhase = label),
      );
      this.history.push(request);
      this.instruction = "";
    } catch (e) {
      this.aiError = message(e);
    } finally {
      this.generating = false;
    }
  }
  use() {
    if (!this.suggestion) return;
    const { content, output, title } = this.suggestion;
    this.previous = { ...this.d };
    this.d = { title, content, output };
    this.popup = "";
    this.resetChat();
    this.changed();
  }
}
