// Fixed script only. Image paths travel in the child environment, never as code.
pub const CLIPBOARD_IMAGE: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
try {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $image = $null
    if ([System.Windows.Forms.Clipboard]::ContainsImage()) {
        $image = [System.Windows.Forms.Clipboard]::GetImage()
    } elseif ([System.Windows.Forms.Clipboard]::ContainsFileDropList()) {
        foreach ($file in [System.Windows.Forms.Clipboard]::GetFileDropList()) {
            if ([IO.Path]::GetExtension($file) -in '.png','.jpg','.jpeg','.bmp' -and [IO.File]::Exists($file)) {
                $image = [System.Drawing.Image]::FromFile($file)
                break
            }
        }
    }
    if ($null -eq $image) {
        [Console]::WriteLine('NO_CLIPBOARD_IMAGE')
        exit 0
    }
    try {
        $image.Save($env:TV87_IMAGE, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally { $image.Dispose() }
    [Console]::WriteLine('OK')
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
"#;

pub(super) const CAPTURE: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
try {
    Add-Type -Name Dpi -Namespace TV -MemberDefinition '
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern bool SetProcessDpiAwarenessContext(System.IntPtr value);
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern System.IntPtr SetThreadDpiAwarenessContext(System.IntPtr value);
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern int GetSystemMetrics(int index);'
    try {
        [void][TV.Dpi]::SetProcessDpiAwarenessContext([IntPtr](-4))
        [void][TV.Dpi]::SetThreadDpiAwarenessContext([IntPtr](-4))
    } catch {}
    Add-Type -AssemblyName System.Drawing
    $bmp=[Drawing.Bitmap]::new([TV.Dpi]::GetSystemMetrics(0),[TV.Dpi]::GetSystemMetrics(1))
    try {
        $g=[Drawing.Graphics]::FromImage($bmp)
        try { $g.CopyFromScreen(0,0,0,0,$bmp.Size) } finally { $g.Dispose() }
        $bmp.Save($env:TV87_IMAGE,[Drawing.Imaging.ImageFormat]::Png)
    } finally { $bmp.Dispose() }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
"#;

pub(super) const WINRT: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
try {
    $stream=[IO.File]::OpenRead($env:TV87_IMAGE)
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $decoderType=[Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
    $bitmapType=[Windows.Graphics.Imaging.SoftwareBitmap,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
    $engineType=[Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
    $resultType=[Windows.Media.Ocr.OcrResult,Windows.Foundation,ContentType=WindowsRuntime]
    $languageType=[Windows.Globalization.Language,Windows.Globalization,ContentType=WindowsRuntime]
    $method=[System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and
        $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation' + [char]96 + '1'
    } | Select-Object -First 1
    function AwaitResult($op,$type) {
        $task=$method.MakeGenericMethod($type).Invoke($null,@($op))
        if (!$task.Wait(15000)) { throw 'WinRT timeout' }
        $task.Result
    }
    $engine=$null
    foreach ($tag in 'zh-Hans-CN','en-US') {
        $engine=$engineType::TryCreateFromLanguage($languageType::new($tag))
        if ($engine) { break }
    }
    if (!$engine) { throw 'Install Windows OCR for zh-Hans-CN or en-US' }
    $random=[IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($stream)
    $decoder=AwaitResult ($decoderType::CreateAsync($random)) $decoderType
    $width=$decoder.PixelWidth
    $height=$decoder.PixelHeight
    $max=$engineType::MaxImageDimension
    if ($width -gt $max -or $height -gt $max) { throw "Image exceeds WinRT OCR limit $max" }
    $bitmap=AwaitResult ($decoder.GetSoftwareBitmapAsync(
        [Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8,
        [Windows.Graphics.Imaging.BitmapAlphaMode]::Ignore)) $bitmapType
    $result=AwaitResult ($engine.RecognizeAsync($bitmap)) $resultType
    $lines=@(foreach ($line in $result.Lines) {
        $x=$width; $y=$height; $right=0; $bottom=0
        foreach ($word in $line.Words) {
            $r=$word.BoundingRect
            if ($r.X -lt $x) { $x=$r.X }
            if ($r.Y -lt $y) { $y=$r.Y }
            if ($r.Right -gt $right) { $right=$r.Right }
            if ($r.Bottom -gt $bottom) { $bottom=$r.Bottom }
        }
        if ($right -gt $x -and $bottom -gt $y) {
            @{text=$line.Text;x=$x;y=$y;w=($right-$x);h=($bottom-$y)}
        }
    })
    [Console]::Write((ConvertTo-Json -Compress -Depth 5 -InputObject @{width=$width;height=$height;lines=$lines}))
} catch {
    [Console]::Error.WriteLine($_.Exception.Message + ' at ' + $_.InvocationInfo.ScriptLineNumber)
    exit 1
} finally {
    if ($bitmap) { $bitmap.Dispose() }
    if ($random) { $random.Dispose() }
    if ($stream) { $stream.Dispose() }
}
"#;
