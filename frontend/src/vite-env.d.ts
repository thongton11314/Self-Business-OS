/// <reference types="vite/client" />
interface ImportMetaEnv {
  readonly VITE_ORGANIZATION_CANISTER_ID?: string;
  readonly VITE_II_DERIVATION_ORIGIN?: string;
}
interface ImportMeta {
  readonly env: ImportMetaEnv;
}
