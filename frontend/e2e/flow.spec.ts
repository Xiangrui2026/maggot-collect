import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { unzipSync, strFromU8 } from "fflate";

test("publish, submit all field types from an anonymous phone, collect and download", async ({
  page,
  browser,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/api/login?as_user=demo");
  await expect(page.locator(".sheet h2")).toHaveText("校园摄影作品征集");
  await page.getByRole("button", { name: "结果包" }).click();
  await expect(page.getByText("作品汇总.xlsx", { exact: true })).toBeVisible();
  await page.locator("#password").fill("pass-123");
  await page.getByRole("button", { name: "发布收集器" }).click();
  const link = await page
    .getByRole("link", { name: "打开填写页" })
    .getAttribute("href");
  expect(link).toContain("/f/");
  await page.getByText("管理收集器", { exact: true }).click();
  const phone = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
  });
  phone.on("pageerror", (e) => errors.push(e.message));
  await phone.goto(link!);
  await phone.getByPlaceholder("请输入发布者提供的密码").fill("pass-123");
  await phone.getByRole("button", { name: "开始填写" }).click();
  await phone.getByPlaceholder("请输入姓名").fill("许林");
  await phone.getByLabel("纪实").check();
  await phone.getByLabel("手机").check();
  await phone.getByLabel("相机").check();
  await phone.getByRole("button", { name: "加粗" }).click();
  await phone.locator(".tiptap").pressSequentially("Hello");
  await phone
    .locator("input[type=file]")
    .setInputFiles({
      name: "作品.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("original"),
    });
  await phone.getByRole("button", { name: "提交", exact: true }).click();
  await expect(phone.getByText("提交成功", { exact: true })).toBeVisible();
  await phone.close();
  await page.getByTitle("刷新").click();
  await expect(page.locator(".job").first()).toContainText("已完成", {
    timeout: 18000,
  });
  await page.getByText("生成最终结果", { exact: true }).click();
  await page.getByText("确认生成", { exact: true }).click();
  const downloaded = page.waitForEvent("download");
  await page.getByText("下载压缩包", { exact: true }).click({ timeout: 18000 });
  const file = await downloaded;
  const entries = unzipSync(readFileSync(await file.path()));
  expect(strFromU8(entries["作品/纪实/许林-作品.txt"])).toBe("original");
  expect(strFromU8(entries["作品介绍/许林.md"])).toContain("**Hello**");
  expect(strFromU8(entries["收集统计.md"])).toContain("相机 · 1 份");
  expect(entries["作品汇总.xlsx"]).toBeTruthy();
  expect(errors).toEqual([]);
});
test("passwordless link and filename extraction template", async ({ page }) => {
  await page.goto("/api/login?as_user=demo");
  await page.getByRole("button", { name: "使用模板" }).click();
  await page.getByRole("button", { name: "课程作业收集" }).click();
  await page.getByRole("button", { name: "发布收集器" }).click();
  const link = await page
    .getByRole("link", { name: "打开填写页" })
    .getAttribute("href");
  await page.context().clearCookies();
  await page.goto(link!);
  await expect(page.getByText("一班")).toBeVisible();
  await expect(page.locator("#gate")).toHaveCount(0);
});
test("mobile guide, natural language and admin access boundary", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await page.locator("#content").fill("我想收集本次活动的志愿时间和意向岗位");
  await page.locator("#output").fill("按岗位整理成表格");
  await page.getByRole("button", { name: "实时预览" }).click();
  await page.getByRole("button", { name: "根据当前文字编排" }).click();
  await expect(page.getByRole("dialog")).toContainText("尚未配置");
  await page.getByRole("button", { name: "关闭" }).click();
  await page.getByRole("link", { name: "使用文档" }).click();
  await expect(page.locator("article h2").first()).toContainText(
    "从一份收集器开始",
  );
  await expect(page.locator(".snippet").first()).toContainText("姓名");
  await page.getByPlaceholder("搜索文档").fill("前导零");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBe(390);
  await page.goto("/api/login?as_user=demo&next=/settings");
  await expect(page.locator("#secret")).toHaveCount(0);
  await page.goto("/api/login?as_user=iam-admin&next=/settings");
  await expect(page.locator("#secret")).toBeVisible();
});
