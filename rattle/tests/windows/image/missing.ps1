# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
# missing.ps1 EXE: runs EXE, whose DLL is not there, with the system's error dialog off (SEM_FAILCRITICALERRORS and SEM_NOGPFAULTERRORBOX, which
# the child process inherits), so that the run does not wait for a person, and prints the exit code in hexadecimal.
param([string]$Exe)
Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public static class Mode { [DllImport("kernel32")] public static extern uint SetErrorMode(uint mode); }
"@
[void][Mode]::SetErrorMode(0x8003)
& $Exe 2>&1
"exit=0x{0:X8}" -f [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]$LASTEXITCODE), 0)
