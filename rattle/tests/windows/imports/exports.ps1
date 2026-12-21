# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
# exports.ps1 LIST: asks Windows itself whether each `dll!function` line of LIST is real: it loads the DLL and looks
# the function up in its export table (LoadLibrary and GetProcAddress, as the loader does for an import). A name that
# the DLL does not export, or one that is listed under another DLL, is a FAIL line. The last line says how
# many were found.
param([string]$List)
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class Probe {
    [DllImport("kernel32", CharSet = CharSet.Ansi)] public static extern IntPtr LoadLibraryA(string name);
    [DllImport("kernel32", CharSet = CharSet.Ansi)] public static extern IntPtr GetProcAddress(IntPtr module, string name);
}
"@
$found = 0; $total = 0
foreach ($line in Get-Content $List) {
    if (-not $line) { continue }
    $dll, $name = $line.Split('!')
    $total++
    $module = [Probe]::LoadLibraryA($dll)
    if ($module -ne [IntPtr]::Zero -and [Probe]::GetProcAddress($module, $name) -ne [IntPtr]::Zero) { $found++ }
    else { Write-Output "FAIL $dll does not export $name" }
}
Write-Output "exports: $found of $total"
if ($found -ne $total) { exit 1 }
