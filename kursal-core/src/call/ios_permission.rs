use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};

#[derive(Clone, Copy)]
pub enum Media {
    Microphone,
    Camera,
}

fn media_type(media: Media) -> Option<&'static AVMediaType> {
    unsafe {
        match media {
            Media::Microphone => AVMediaTypeAudio,
            Media::Camera => AVMediaTypeVideo,
        }
    }
}

fn authorization(media_type: &AVMediaType) -> AVAuthorizationStatus {
    unsafe { AVCaptureDevice::authorizationStatusForMediaType(media_type) }
}

pub fn status(media: Media) -> &'static str {
    let Some(media_type) = media_type(media) else {
        return "unknown";
    };
    match authorization(media_type) {
        AVAuthorizationStatus::Authorized => "granted",
        AVAuthorizationStatus::Denied => "denied",
        AVAuthorizationStatus::Restricted => "restricted",
        AVAuthorizationStatus::NotDetermined => "undetermined",
        _ => "unknown",
    }
}

pub fn request(media: Media) -> bool {
    let Some(media_type) = media_type(media) else {
        return false;
    };
    match authorization(media_type) {
        AVAuthorizationStatus::Authorized => true,
        AVAuthorizationStatus::NotDetermined => {
            let (tx, rx) = std::sync::mpsc::channel();
            let handler = RcBlock::new(move |granted: Bool| {
                let _ = tx.send(granted.as_bool());
            });
            unsafe {
                AVCaptureDevice::requestAccessForMediaType_completionHandler(media_type, &handler);
            }
            rx.recv().unwrap_or(false)
        }
        _ => false,
    }
}
