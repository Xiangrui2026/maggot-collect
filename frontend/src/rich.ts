import {
  Component,
  ElementRef,
  EventEmitter,
  Input,
  Output,
  ViewChild,
  AfterViewInit,
  OnDestroy,
} from "@angular/core";
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { Icon } from "./icon";
@Component({
  selector: "mc-rich",
  imports: [Icon],
  template: ` <div class="rich">
    <div class="rich-tools">
      @for (item of tools; track item[0]) {
        <button
          type="button"
          class="icon-btn"
          [title]="item[2]"
          [attr.aria-label]="item[2]"
          [class.is-active]="editor?.isActive(item[1])"
          (mousedown)="$event.preventDefault()"
          (click)="apply(item[1])"
        >
          <mc-icon [name]="item[0]" />
        </button>
      }
    </div>
    <div
      #host
      [class.empty]="!editor || editor.isEmpty"
      class="rich-host"
    ></div>
  </div>`,
})
export class Rich implements AfterViewInit, OnDestroy {
  @Input() label = "";
  @Output() changed = new EventEmitter<unknown>();
  @ViewChild("host", { static: true }) host!: ElementRef<HTMLElement>;
  editor?: Editor;
  tools = [
    ["bold", "bold", "加粗"],
    ["italic", "italic", "斜体"],
    ["strike", "strike", "删除线"],
    ["list", "bulletList", "无序列表"],
    ["numbers", "orderedList", "有序列表"],
  ];
  ngAfterViewInit() {
    this.editor = new Editor({
      element: this.host.nativeElement,
      extensions: [
        StarterKit.configure({
          heading: false,
          code: false,
          codeBlock: false,
          blockquote: false,
          horizontalRule: false,
          underline: false,
          link: false,
        }),
      ],
      editorProps: {
        attributes: {
          role: "textbox",
          "aria-label": this.label,
          "aria-multiline": "true",
        },
      },
      onUpdate: ({ editor }) =>
        this.changed.emit(editor.isEmpty ? null : editor.getJSON()),
    });
  }
  apply(key: string) {
    const chain = this.editor!.chain().focus();
    if (key.endsWith("List")) chain.toggleList(key, "listItem").run();
    else chain.toggleMark(key).run();
  }
  ngOnDestroy() {
    this.editor?.destroy();
  }
}
