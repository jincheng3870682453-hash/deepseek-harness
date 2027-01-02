/** Compiled native Windows accelerator binaries. */
export interface WindowsAcceleratorBinaries {
  readonly fastExe: string
  readonly packExe: string
}

/**
 * Build `dsh-fast.exe` and `dsh-pack.exe` from the zero-dependency Rust crate.
 * @param options - Optional directory to copy the launcher into.
 * @returns Paths of the compiled binaries.
 */
export function buildWindowsAccelerator(options?: { readonly destination?: string | undefined }): WindowsAcceleratorBinaries
