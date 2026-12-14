import "vue";

declare module "vue" {
  interface HTMLAttributes {
    "data-testid"?: string;
    "data-revision"?: string;
    "data-next-offset"?: string | number;
    "data-index"?: number;
    "data-status"?: string;
    "data-segment"?: number;
  }
}
