// Minimal reproduction: spawn the WinRT OCR script exactly like
// ocr_pdf_pages_via_winrt does (powershell -File + .env() + CREATE_NO_WINDOW).
use std::io::Write;
use std::process::Command;

fn configure_background_command(command: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = command;
    }
}

fn run_once(pdf: &str, tag: &str) -> Result<(), String> {
    let script = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$pdfPath = $env:DOC_SEARCHER_PDF_PATH
$pageMarker = $env:DOC_SEARCHER_PAGE_MARKER
[Console]::Error.WriteLine("DIAG pre pdfPath=[$pdfPath] marker=[$pageMarker]")
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
$null = [Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType=WindowsRuntime]

$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
})[0]

function Await($WinRtTask, $ResultType) {
    $asTask = $asTaskGeneric.MakeGenericMethod($ResultType)
    $netTask = $asTask.Invoke($null, @($WinRtTask))
    try {
        $netTask.Wait(-1) | Out-Null
    } catch {
        $ex = $_.Exception
        $depth = 0
        while ($null -ne $ex -and $depth -lt 6) {
            [Console]::Error.WriteLine("DIAG ex[$depth] type=$($ex.GetType().FullName) HResult=0x$($ex.HResult.ToString('X8')) Message=$($ex.Message)")
            $ex = $ex.InnerException
            $depth++
        }
        throw
    }
    $netTask.Result
}

$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($pdfPath)) ([Windows.Storage.StorageFile])
$pdf = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
$ocr = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
if ($null -eq $ocr) { exit 2 }
[Console]::Error.WriteLine("DIAG post pdfPath=[$pdfPath] pages=$($pdf.PageCount) marker=[$pageMarker]")

$failedPages = 0
for ($i = 0; $i -lt [Math]::Min([int]$pdf.PageCount, 3); $i++) {
    try {
        $page = $pdf.GetPage([uint32]$i)
        $renderOpts = New-Object Windows.Data.Pdf.PdfPageRenderOptions
        $stream = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
        Await ($page.RenderToStreamAsync($stream, $renderOpts)) ([Windows.Storage.Streams.InMemoryRandomAccessStream]) | Out-Null
        $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
        $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
        $result = Await ($ocr.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
        $marker = $pageMarker -replace '\{N\}', ($i + 1)
        Write-Output $marker
        Write-Output $result.Text
        $page.Dispose()
    } catch {
        $failedPages++
    }
}
exit 0
"#;
    let script_path = std::env::temp_dir().join(format!(
        "docsearcher-repro-{}-{}.ps1",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let mut f = std::fs::File::create(&script_path).map_err(|e| format!("[{tag}] create: {e}"))?;
    f.write_all(script.as_bytes())
        .map_err(|e| format!("[{tag}] write: {e}"))?;
    drop(f);

    let mut command = Command::new("powershell");
    configure_background_command(&mut command);
    let output = command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .env("DOC_SEARCHER_PDF_PATH", pdf)
        .env("DOC_SEARCHER_PAGE_MARKER", "===REPRO-PAGE-{N}===")
        .output()
        .map_err(|e| format!("[{tag}] spawn: {e}"))?;

    let _ = std::fs::remove_file(&script_path);

    let stderr = String::from_utf8_lossy(&output.stderr);
    println!(
        "[{tag}] status={} stderr: {}",
        output.status,
        stderr.lines().take(3).collect::<Vec<_>>().join(" | ")
    );
    if !output.status.success() {
        return Err(format!(
            "[{tag}] FAILED status={} stderr={stderr}",
            output.status
        ));
    }
    Ok(())
}

#[test]
#[ignore]
fn winrt_spawn_repro() {
    let pdf = std::env::var("REPRO_PDF").unwrap_or_else(|_| {
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-7-kl_-gabrieljan.pdf"
            .to_string()
    });
    run_once(&pdf, "solo").expect("solo run");
}

#[test]
#[ignore]
fn winrt_spawn_concurrent_repro() {
    let pdfs = [
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-7-kl_-gabrieljan.pdf",
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-8-kl_-gabrieljan.pdf",
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-9-kl_-gabrieljan_compressed-1.pdf",
    ];
    let mut handles = Vec::new();
    for (i, pdf) in pdfs.iter().enumerate() {
        let pdf = pdf.to_string();
        let tag = format!("t{i}");
        handles.push(std::thread::spawn(move || run_once(&pdf, &tag)));
    }
    let mut failures = Vec::new();
    for h in handles {
        match h.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => failures.push(e),
            Err(_) => failures.push("thread panicked".to_string()),
        }
    }
    assert!(
        failures.is_empty(),
        "failures:\n{}",
        failures.join("\n---\n")
    );
}

#[test]
#[ignore]
fn winrt_spawn_sequential_repro() {
    let pdfs = [
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-7-kl_-gabrieljan.pdf",
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-8-kl_-gabrieljan.pdf",
        r"C:\Users\максим\Documents\school_studying\chemistry\himija_-uchebnik_-9-kl_-gabrieljan_compressed-1.pdf",
    ];
    for (i, pdf) in pdfs.iter().enumerate() {
        run_once(pdf, &format!("seq{i}")).unwrap_or_else(|e| panic!("{e}"));
    }
}
