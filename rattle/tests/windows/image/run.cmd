@echo off
rem Copyright 2026 Open Rattle contributors
rem SPDX-License-Identifier: Apache-2.0
rem run.cmd FOLDER: runs each NAME.exe of FOLDER that build.sh wrote (next to image_test.dll), and prints for each its standard output
rem and error and its exit code, as `cmd` prints it. Then it takes the DLL away and runs calls.exe (which imports from it) and none.exe
rem (which does not), and puts it back. The text, with its carriage returns removed, is expected.txt.
setlocal enabledelayedexpansion
for %%p in (calls tail names unused forward none order) do (
  echo == %%p
  "%~1\%%p.exe" 2>&1
  echo exit=!errorlevel!
)
echo == the DLL is not there
ren "%~1\image_test.dll" image_test.away
echo -- calls
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0missing.ps1" "%~1\calls.exe"
echo -- none
"%~1\none.exe" 2>&1
echo exit=!errorlevel!
ren "%~1\image_test.away" image_test.dll
