package dev.abhinandmv.pocketdeck

import com.journeyapps.barcodescanner.CaptureActivity

/** ZXing's scanner, locked to portrait in the manifest (the library's own screen is landscape). */
class PortraitScanActivity : CaptureActivity()
