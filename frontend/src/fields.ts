import {
  Component,
  Input,
  Pipe,
  PipeTransform,
  OnChanges,
} from "@angular/core";
import { FormsModule } from "@angular/forms";
import { marked } from "marked";
import DOMPurify from "dompurify";
import { Block, size } from "./api";
import { Icon } from "./icon";
import { Rich } from "./rich";

@Pipe({ name: "md" })
export class Markdown implements PipeTransform {
  transform(text: string) {
    return DOMPurify.sanitize(
      marked.parse(text, { async: false, breaks: true }),
      {
        ALLOWED_TAGS: [
          "h1",
          "h2",
          "h3",
          "h4",
          "p",
          "strong",
          "em",
          "u",
          "blockquote",
          "pre",
          "code",
          "ol",
          "li",
          "ul",
          "a",
          "br",
          "hr",
          "del",
          "table",
          "tr",
          "td",
          "th",
          "tbody",
          "thead",
        ],
        ALLOWED_ATTR: ["href", "title"],
        ALLOWED_URI_REGEXP: /^https?:\/\//i,
      },
    );
  }
}
@Component({
  selector: "mc-fields",
  imports: [FormsModule, Markdown, Icon, Rich],
  templateUrl: "fields.html",
})
export class Fields implements OnChanges {
  @Input({ required: true }) blocks: Block[] = [];
  @Input() title = "";
  @Input() compact = false;
  @Input() preview = false;
  @Input() aiFields: string[] = [];
  a: Record<string, any> = Object.create(null);
  files: Record<string, File[]> = Object.create(null);
  size = size;
  issue = "";
  invalid = "";
  drag = "";
  ngOnChanges() {
    this.issue = "";
    this.invalid = "";
  }
  toggle(key: string, x: string) {
    const cur: string[] = this.a[key] || [];
    this.a[key] = cur.includes(x) ? cur.filter((v) => v !== x) : [...cur, x];
  }
  add(key: string, list: FileList | null) {
    this.drag = "";
    if (!list) return;
    this.invalid = key;
    this.issue = "";
    const existing = Object.values(this.files).flat();
    const adding = [...list];
    if (adding.some((f) => f.size > 100 * 1024 * 1024))
      this.issue = "单个文件不能超过 100 MiB";
    else if (adding.some((f) => !f.size)) this.issue = "无法上传空文件";
    else if (
      existing.length + adding.length > 10 ||
      [...existing, ...adding].reduce((n, f) => n + f.size, 0) >
        500 * 1024 * 1024
    )
      this.issue = "每份答卷最多 10 个文件，合计 500 MiB";
    else {
      this.files[key] = [...(this.files[key] || []), ...adding];
      this.invalid = "";
    }
  }
  payload(): FormData | null {
    this.issue = "";
    this.invalid = "";
    for (const f of this.blocks) {
      if (f.markdown || !f.required) continue;
      const value = f.kind === "file" ? this.files[f.name] : this.a[f.name];
      if (
        !value ||
        !String(value).trim() ||
        (Array.isArray(value) && !value.length)
      ) {
        this.issue =
          "请" + (f.kind === "file" ? "上传" : "填写") + "「" + f.name + "」";
        this.invalid = f.name;
        setTimeout(() =>
          document
            .querySelector(".question.invalid")
            ?.scrollIntoView({ behavior: "smooth", block: "center" }),
        );
        return null;
      }
    }
    const data = new FormData();
    data.append("answers", JSON.stringify(this.a));
    for (const [key, files] of Object.entries(this.files))
      for (const file of files) data.append("file:" + key, file);
    return data;
  }
}
