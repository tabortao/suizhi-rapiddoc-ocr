@echo off
chcp 65001 >nul
setlocal

rem ============================================================
rem  修改下面的 INPUT 为你的文件路径（可含空格，不要加引号）
rem  也可以直接把图片/PDF 拖到本脚本上，或把路径作为第一个参数传入
rem ============================================================
set "INPUT=I:\Lei\Pictures\WinShun\WinShun_20261214_181859.png"
if not "%~1"=="" set "INPUT=%~1"

rem 档位: fast / balanced / accurate
set "PROFILE=balanced"

rem 输出格式: all / md / middle / content_list
set "FORMAT=all"

rem ------------------------------------------------------------
rem  定位 exe：依次尝试下面这些位置，取第一个存在的
rem   1. 本脚本同目录              （发布包解压后的布局）
rem   2. 本脚本目录\target\release  （在仓库根目录双击本脚本）
rem   3. 上一级\target\release
rem   4. 当前工作目录\target\release
rem   5. 当前工作目录
rem ------------------------------------------------------------
set "EXE=%~dp0suizhi-rapiddoc-ocr.exe"
if exist "%EXE%" goto :got_exe
set "EXE=%~dp0target\release\suizhi-rapiddoc-ocr.exe"
if exist "%EXE%" goto :got_exe
set "EXE=%~dp0..\target\release\suizhi-rapiddoc-ocr.exe"
if exist "%EXE%" goto :got_exe
set "EXE=%CD%\target\release\suizhi-rapiddoc-ocr.exe"
if exist "%EXE%" goto :got_exe
set "EXE=%CD%\suizhi-rapiddoc-ocr.exe"
if exist "%EXE%" goto :got_exe
set "EXE="

:got_exe
if not defined EXE (
    echo [错误] 未找到 suizhi-rapiddoc-ocr.exe，已尝试以下位置:
    echo   %~dp0suizhi-rapiddoc-ocr.exe
    echo   %~dp0target\release\suizhi-rapiddoc-ocr.exe
    echo   %~dp0..\target\release\suizhi-rapiddoc-ocr.exe
    echo   %CD%\target\release\suizhi-rapiddoc-ocr.exe
    echo.
    echo 请先在本项目目录执行: cargo build --release
    echo 或把 exe 与本脚本放在同一目录。
    pause
    exit /b 1
)

if not exist "%INPUT%" (
    echo [错误] 输入文件不存在: %INPUT%
    echo 请修改本脚本的 INPUT，或把文件拖到本脚本上。
    pause
    exit /b 1
)

echo 程序: %EXE%
echo 输入: %INPUT%
echo.

echo [1/3] 检查原生运行库...
"%EXE%" runtime status
if errorlevel 1 goto :fail

echo.
echo [2/3] 准备模型（缺失会自动下载，balanced 约 800 MB，首次较慢）...
"%EXE%" models fetch --profile %PROFILE%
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
echo 模型下载中断可直接重跑本脚本，已下载的模型会跳过。
pause
exit /b 1
