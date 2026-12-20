import { Component, inject, OnInit } from "@angular/core";
import { RouterLink } from "@angular/router";
import { FormsModule } from "@angular/forms";
import { DatePipe } from "@angular/common";
import { Icon } from "./icon";
import { Site, call, shareLink, message, size } from "./api";

type FormInfo = {
  id: string;
  title: string;
  active: boolean;
  count: number;
  created: number;
  bytes: number;
  last: number | null;
};
@Component({
  selector: "mc-mine",
  imports: [RouterLink, Icon, DatePipe, FormsModule],
  template: ` <main class="page">
    <div class="titlebar">
      <h1>我的收集器</h1>
      <a class="primary" routerLink="/"><mc-icon name="plus" />新建收集器</a>
    </div>
    @if (!site.loaded() || loading) {
      <div class="card pad muted">正在加载…</div>
    } @else if (!site.profile().user) {
      <section class="card pad center welcome">
        <img src="folder.svg" alt="" />
        <h2>登录后管理收集器</h2>
        <p class="muted">查看答卷进度、处理待核对项，生成并下载收集结果。</p>
        <button class="primary" (click)="site.login()">使用 IAM 登录</button>
      </section>
    } @else if (error) {
      <div class="card pad error">
        {{ error }} <button class="text-btn" (click)="ngOnInit()">重试</button>
      </div>
    } @else if (!items.length) {
      <section class="card pad center welcome">
        <img src="folder.svg" alt="" />
        <h2>还没有收集器</h2>
        <p class="muted">可以从模板开始，先预览填写页和结果包。</p>
        <a class="primary" routerLink="/">创建第一个收集器</a>
      </section>
    } @else {
      <div class="row between search-bar">
        <div class="segments">
          @for (t of filters; track t) {
            <button
              [class.selected]="filter === $index"
              (click)="filter = $index"
            >
              {{ t }}
            </button>
          }
        </div>
        <div class="search">
          <mc-icon name="search" /><input
            type="search"
            placeholder="搜索标题"
            [(ngModel)]="query"
          />
        </div>
      </div>
      <div class="collection-list">
        @for (item of visible; track item.id) {
          <section class="card collection">
            <div class="row between">
              <span class="folder-icon"><mc-icon name="folder" /></span
              ><span class="badge" [class.off]="!item.active">{{
                item.active ? "收集中" : "已暂停"
              }}</span>
            </div>
            <h2>
              <a [routerLink]="['/manage', item.id]">{{ item.title }}</a>
            </h2>
            <div class="muted">
              {{ item.count }} 份答卷 · {{ size(item.bytes) }} 附件
            </div>
            <div class="tip">
              创建于 {{ item.created * 1000 | date: "yyyy-MM-dd HH:mm" }}
            </div>
            <div class="row between foot">
              <button class="text-btn" (click)="site.copy(share(item.id))">
                <mc-icon name="link" />复制链接</button
              ><a class="secondary" [routerLink]="['/manage', item.id]"
                >管理<mc-icon name="right"
              /></a>
            </div>
          </section>
        } @empty {
          <div class="muted pad">没有符合条件的收集器。</div>
        }
      </div>
    }
  </main>`,
})
export class Mine implements OnInit {
  site = inject(Site);
  items: FormInfo[] = [];
  error = "";
  loading = true;
  query = "";
  filters = ["全部", "收集中", "已暂停"];
  filter = 0;
  size = size;
  share = shareLink;
  get visible() {
    return this.items.filter(
      (i) =>
        i.title.toLowerCase().includes(this.query.trim().toLowerCase()) &&
        (!this.filter || i.active === (this.filter === 1)),
    );
  }
  async ngOnInit() {
    await this.site.ready;
    this.error = "";
    try {
      if (this.site.profile().user)
        this.items = (await call<{ items: FormInfo[] }>("forms")).items;
    } catch (e) {
      this.error = message(e);
    } finally {
      this.loading = false;
    }
  }
}
