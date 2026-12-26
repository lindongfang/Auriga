import "vue";

declare module "vue" {
  interface HTMLAttributes {
    "data-tauri-drag-region"?: boolean | "" | "true" | "false" | undefined;
    "data-rail-tip"?: string | undefined;
    "data-rail-kbd"?: string | undefined;
    "data-session-tip"?: string | undefined;
  }
}
