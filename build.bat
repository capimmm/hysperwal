@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo Fechando o Hysperwal se estiver aberto...
taskkill /f /im hysperwal.exe >nul 2>&1

echo [1/2] Compilando o app...
cargo build --release -p hysperwal
if errorlevel 1 goto erro

echo [2/2] Compilando o instalador (com o app embutido)...
cargo build --release -p setup-hysperwal --features embed-payload
if errorlevel 1 goto erro

if not exist dist mkdir dist
copy /y target\release\hysperwal.exe dist\hysperwal.exe >nul
copy /y target\release\setup-hysperwal.exe dist\Hysperwal-Setup.exe >nul
echo.
echo Pronto! Os arquivos estao na pasta dist\
echo   dist\hysperwal.exe        (app)
echo   dist\Hysperwal-Setup.exe  (instalador)
pause
exit /b 0

:erro
echo.
echo ERRO na compilacao. Copie a mensagem acima e mande para o Claude.
pause
exit /b 1
