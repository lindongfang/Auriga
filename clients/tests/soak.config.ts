import { defineConfig } from "@playwright/test";
import base from "./bench.config";

export default defineConfig(base, { testMatch: "bench-soak.ts", workers: 2 });
