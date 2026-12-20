import { Component, OnInit, inject } from "@angular/core";
import { FormsModule } from "@angular/forms";
import { RouterLink } from "@angular/router";
import { Icon } from "./icon";
import { Markdown } from "./fields";
import { Site } from "./api";
type Section = {
  heading: string;
  id: string;
  parts: { code: boolean; text: string }[];
};
@Component({
  selector: "mc-docs",
  imports: [RouterLink, Icon, FormsModule, Markdown],
  template: ` <main class="page docs">
    <div class="titlebar">
      <h1>使用文档</h1>
      <a class="secondary" routerLink="/"><mc-icon name="plus" />新建收集器</a>
    </div>
    <div class="guide-layout">
      <aside class="guide-menu card">
        <div class="search">
          <mc-icon name="search" /><input
            type="search"
            aria-label="搜索文档"
            placeholder="搜索文档"
            [(ngModel)]="query"
          />
        </div>
        <div class="toc">
          @for (s of visible; track s.id) {
            <a
              [href]="'/docs#' + s.id"
              (click)="$event.preventDefault(); jump(s.id)"
              >{{ s.heading }}</a
            >
          }
        </div>
        <a class="text-btn" href="guide.md" download
          ><mc-icon name="download" />下载 Markdown 文档</a
        >
      </aside>
      <article class="card">
        @for (s of visible; track s.id) {
          <section [id]="s.id">
            <h2>{{ s.heading }}</h2>
            @for (part of s.parts; track $index) {
              @if (part.code) {
                <div class="snippet">
                  <button class="text-btn" (click)="site.copy(part.text)">
                    <mc-icon name="copy" />复制
                  </button>
                  <pre>{{ part.text }}</pre>
                </div>
              } @else {
                <div class="markdown" [innerHTML]="part.text | md"></div>
              }
            }
          </section>
        } @empty {
          <p class="pad muted">
            {{ loaded ? "没有找到相关内容。" : "正在读取文档…" }}
          </p>
        }
      </article>
    </div>
  </main>`,
})
export class Docs implements OnInit {
  site = inject(Site);
  query = "";
  loaded = false;
  sections: Section[] = [];
  get visible() {
    const key = this.query.trim().toLowerCase();
    return this.sections.filter(
      (s) =>
        s.heading.toLowerCase().includes(key) ||
        s.parts.some((p) => p.text.toLowerCase().includes(key)),
    );
  }
  async ngOnInit() {
    try {
      const res = await fetch("/guide.md");
      if (!res.ok) throw Error();
      const md = await res.text();
      this.sections = md
        .split(/^## /m)
        .slice(1)
        .map((s, i) => {
          const [heading, ...body] = s.split("\n");
          return {
            heading: heading.trim(),
            id: "part-" + (i + 1),
            parts: body
              .join("\n")
              .split(/^\x60{3}\w*\s*$/m)
              .map((text, j) => ({ text: text.trim(), code: !!(j % 2) }))
              .filter((p) => p.text),
          };
        });
      if (location.hash)
        window.setTimeout(() => this.jump(location.hash.slice(1)), 80);
    } catch {
      this.site.notice("读取文档失败，请刷新重试");
    } finally {
      this.loaded = true;
    }
  }
  jump(id: string) {
    if (!/^part-\d+$/.test(id)) return;
    history.replaceState(null, "", "#" + id);
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth" });
  }
}
