param(
    [Parameter(Mandatory=$true)][string]$Pptx,
    [Parameter(Mandatory=$true)][string]$Plan,
    [Parameter(Mandatory=$true)][string]$PreviewDir,
    [Parameter(Mandatory=$true)][string]$PdfOut
)
$ErrorActionPreference = 'Stop'
$pp = $null
$pres = $null
try {
    $pp = New-Object -ComObject PowerPoint.Application
    $pres = $pp.Presentations.Open($Pptx, $false, $false, $false)
    $planData = Get-Content -LiteralPath $Plan -Raw -Encoding UTF8 | ConvertFrom-Json
    $effectIds = @{ fade = 10; zoom = 23; wipe_left = 22; wipe_right = 22; appear = 1 }
    $total = 0
    foreach ($prop in $planData.PSObject.Properties) {
        $slideIndex = [int]$prop.Name
        $slide = $pres.Slides.Item($slideIndex)
        $seq = $slide.TimeLine.MainSequence
        $first = $true
        foreach ($item in $prop.Value) {
            $shape = $null
            try { $shape = $slide.Shapes.Item($item.name) } catch { $shape = $null }
            if ($null -eq $shape) {
                Write-Warning "slide ${slideIndex}: shape '$($item.name)' not found"
                continue
            }
            $effectId = $effectIds[[string]$item.effect]
            if ($null -eq $effectId) { $effectId = 10 }
            # WithPrevious(2) for the first effect starts automatically as soon as
            # the slide appears; AfterPrevious(3) runs each subsequent effect.
            $trigger = if ($first) { 2 } else { 3 }
            $effect = $seq.AddEffect($shape, $effectId, 0, $trigger)
            $effect.Timing.Duration = [single]$item.duration
            if ($item.delay) { $effect.Timing.TriggerDelayTime = [single]$item.delay }
            $total++
            $first = $false
        }
        try { $slide.SlideShowTransition.EntryEffect = 3849 } catch { Write-Warning "transition on slide $slideIndex failed: $($_.Exception.Message)" }
    }
    $pres.Save()
    Write-Host "Applied $total animation effects to $($pres.Slides.Count) slides."

    if (-not (Test-Path -LiteralPath $PreviewDir)) { New-Item -ItemType Directory -Path $PreviewDir | Out-Null }
    foreach ($slide in $pres.Slides) {
        $out = Join-Path $PreviewDir ("Slide{0:D2}.png" -f $slide.SlideIndex)
        $slide.Export($out, "PNG", 1600, 900)
    }
    $pres.SaveAs($PdfOut, 32)
    $pres.Close()
    $pres = $null
    Write-Host "Preview PNGs in $PreviewDir"
    Write-Host "PDF saved to $PdfOut"
}
catch {
    Write-Host ("ERROR: " + $_.Exception.Message + " (script line " + $_.InvocationInfo.ScriptLineNumber + ")")
    throw
}
finally {
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($null -ne $pp) { try { $pp.Quit() } catch {}; try { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($pp) } catch {} }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
