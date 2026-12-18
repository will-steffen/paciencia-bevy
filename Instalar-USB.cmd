@echo off
setlocal
where pwsh.exe >nul 2>&1
if errorlevel 1 (
    powershell.exe -NoProfile -File "%~dp0android\android.ps1" -SomenteInstalar
) else (
    pwsh.exe -NoProfile -File "%~dp0android\android.ps1" -SomenteInstalar
)
set "result=%errorlevel%"
if not "%result%"=="0" echo Falha. Consulte o README.md.
if not defined PACIENCIA_SEM_PAUSA pause
exit /b %result%
