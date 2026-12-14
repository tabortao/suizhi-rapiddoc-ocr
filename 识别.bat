@echo off
chcp 65001 >nul
setlocal

rem ============================================================
rem  只需修改下面这一行的 INPUT 为你的文件路径（可含空格，保留双引号）
rem ============================================================
set "INPUT=D:\你的目录\扫描件.pdf"

rem 档位: fast / balanced / accurate
set "PROFILE=balanced"

rem 输出格式: all / md / middle / content_list
set "FORMAT=all"

set "EXE=%~dp0suizhi-rapiddoc-ocr.exe"

if not exist "%EXE%" (
    echo [错误] 找不到 %EXE%
    echo 请先执行 cargo build --release,并把 exe 与本脚本放在同一目录。
    pause
    exit /b 1
)

if not exist "%INPUT%" (
    echo [错误] 输入文件不存在: %INPUT%
    pause
    exit /b 1
)

echo [1/3] 检查原生运行库...
"%EXE%" runtime status
if errorlevel 1 goto :fail

echo.
echo [2/3] 检查模型（缺失会自动下载）...
"%EXE%" models check
if errorlevel 1 goto :fail

echo.
echo [3/3] 开始识别: %INPUT%
for %%F in ("%INPUT%") do set "OUTDIR=%%~dpFoutput"
"%EXE%" parse "%INPUT%" --profile %PROFILE% --format %FORMAT% -o "%OUTDIR%"
if errorlevel 1 goto :fail

echo.
echo 完成。产物目录: %OUTDIR%
pause
exit /b 0

:fail
echo.
echo 执行失败。可先运行: "%EXE%" doctor
pause
exit /b 1
