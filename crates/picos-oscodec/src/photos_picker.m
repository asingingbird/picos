#import <Cocoa/Cocoa.h>
#import <Foundation/Foundation.h>
#include <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

typedef void (*PicosPhotosCallback)(
    void *context,
    const char *const *paths,
    size_t count,
    const char *error_utf8
);

// Minimal protocol declarations mirroring Apple's PHPicker.h selectors so we
// never link PhotosUI.framework at load time and keep macOS 11-12 launchable.
@protocol PicosPHPickerConfiguration <NSObject>
@property (nonatomic) NSInteger preferredAssetRepresentationMode;
@property (nonatomic) NSInteger selection;
@property (nonatomic) NSInteger selectionLimit;
@property (nonatomic, copy, nullable) id filter;
@end

@protocol PicosPHPickerResult <NSObject>
@property (nonatomic, readonly) NSItemProvider *itemProvider;
@end

@protocol PicosPHPickerViewControllerDelegate <NSObject>
- (void)picker:(NSViewController *)picker didFinishPicking:(NSArray *)results;
@end

@protocol PicosPHPickerViewController <NSObject>
@property (nonatomic, weak, nullable) id<PicosPHPickerViewControllerDelegate> delegate;
- (instancetype)initWithConfiguration:(id)configuration;
@end

static BOOL picos_load_photos_ui(void) {
    static BOOL sAvailable = NO;
    static dispatch_once_t sOnce;
    dispatch_once(&sOnce, ^{
        NSOperatingSystemVersion ver = [NSProcessInfo processInfo].operatingSystemVersion;
        if (ver.majorVersion < 13) {
            return;
        }
        NSBundle *bundle = [NSBundle bundleWithPath:@"/System/Library/Frameworks/PhotosUI.framework"];
        if (bundle == nil || ![bundle load]) {
            return;
        }
        Class vcClass = NSClassFromString(@"PHPickerViewController");
        Class cfgClass = NSClassFromString(@"PHPickerConfiguration");
        sAvailable = (vcClass != Nil && cfgClass != Nil);
    });
    return sAvailable;
}

static NSString *picos_sanitize_stem(NSString *raw) {
    if (raw == nil) {
        return @"photo";
    }
    NSMutableString *out = [NSMutableString stringWithCapacity:MIN(raw.length, (NSUInteger)120)];
    NSCharacterSet *ctrl = [NSCharacterSet controlCharacterSet];
    for (NSUInteger i = 0; i < raw.length; i++) {
        unichar ch = [raw characterAtIndex:i];
        if (ch == '/' || ch == '\\' || ch == ':' || ch == 0 || [ctrl characterIsMember:ch]) {
            continue;
        }
        [out appendFormat:@"%C", ch];
    }
    NSString *trimmed = [out stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    while ([trimmed hasPrefix:@"."]) {
        trimmed = [trimmed substringFromIndex:1];
    }
    if (trimmed.length == 0) {
        return @"photo";
    }
    if (trimmed.length > 120) {
        NSRange range = [trimmed rangeOfComposedCharacterSequencesForRange:NSMakeRange(0, 120)];
        trimmed = [trimmed substringWithRange:range];
        if (trimmed.length == 0) {
            return @"photo";
        }
    }
    return trimmed;
}

static NSString *picos_sanitize_ext(NSString *raw, NSString *fallback) {
    NSString *source = (raw != nil && raw.length > 0) ? raw : fallback;
    if (source == nil || source.length == 0) {
        return @"bin";
    }
    NSMutableString *out = [NSMutableString stringWithCapacity:MIN(source.length, (NSUInteger)10)];
    for (NSUInteger i = 0; i < source.length && out.length < 10; i++) {
        unichar ch = [source characterAtIndex:i];
        BOOL isAsciiAlnum = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9');
        if (isAsciiAlnum) {
            [out appendFormat:@"%C", ch];
        }
    }
    if (out.length == 0) {
        return (fallback != nil && fallback.length > 0) ? fallback : @"bin";
    }
    return out;
}

static BOOL picos_is_image_ext(NSString *extLower) {
    static NSSet<NSString *> *sExts = nil;
    static dispatch_once_t sOnce;
    dispatch_once(&sOnce, ^{
        sExts = [NSSet setWithArray:@[
            @"heic", @"heif", @"jpg", @"jpeg", @"png", @"dng",
            @"tif", @"tiff", @"webp", @"gif", @"bmp", @"avif", @"jxl"
        ]];
    });
    return [sExts containsObject:extLower];
}

static BOOL picos_is_video_ext(NSString *extLower) {
    static NSSet<NSString *> *sExts = nil;
    static dispatch_once_t sOnce;
    dispatch_once(&sOnce, ^{
        sExts = [NSSet setWithArray:@[@"mov", @"mp4", @"m4v"]];
    });
    return [sExts containsObject:extLower];
}

static NSString *picos_strip_matching_ext(NSString *raw, NSString *ext) {
    if (raw == nil || ext == nil || ext.length == 0) {
        return raw;
    }
    NSString *suffix = [@"." stringByAppendingString:ext];
    if (raw.length > suffix.length &&
        [raw compare:suffix
             options:(NSCaseInsensitiveSearch | NSAnchoredSearch | NSBackwardsSearch)
               range:NSMakeRange(raw.length - suffix.length, suffix.length)] == NSOrderedSame) {
        return [raw substringToIndex:raw.length - suffix.length];
    }
    return raw;
}

static NSString *picos_reserve_stem(
    NSString *destDir,
    NSString *baseStem,
    NSString *primaryExt,
    NSString * _Nullable pairedExt,
    NSMutableSet<NSString *> *usedStems
) {
    NSFileManager *fm = [NSFileManager defaultManager];
    for (NSUInteger suffix = 0; suffix < 100000; suffix++) {
        NSString *stem = (suffix == 0)
            ? baseStem
            : [NSString stringWithFormat:@"%@-%lu", baseStem, (unsigned long)suffix];
        NSString *key = [stem lowercaseString];
        if ([usedStems containsObject:key]) {
            continue;
        }
        NSString *primaryPath = [destDir stringByAppendingPathComponent:
            [NSString stringWithFormat:@"%@.%@", stem, primaryExt]];
        BOOL exists = [fm fileExistsAtPath:primaryPath];
        if (!exists && pairedExt != nil) {
            NSString *pairedPath = [destDir stringByAppendingPathComponent:
                [NSString stringWithFormat:@"%@.%@", stem, pairedExt]];
            exists = [fm fileExistsAtPath:pairedPath];
        }
        if (!exists) {
            [usedStems addObject:key];
            return stem;
        }
    }
    NSString *fallback = [NSString stringWithFormat:@"%@-%@", baseStem, [[NSUUID UUID] UUIDString]];
    [usedStems addObject:[fallback lowercaseString]];
    return fallback;
}

static NSString *picos_copy_temp_url(
    NSURL *sourceURL,
    NSString *destDir,
    NSString * _Nullable suggestedStem,
    NSString * _Nullable reservedStem,
    NSString *fallbackExt,
    NSMutableSet<NSString *> *usedStems,
    NSString * _Nullable *outStem,
    NSError **outError
) {
    NSURL *resolvedURL = [sourceURL URLByResolvingSymlinksInPath];
    if (resolvedURL == nil) {
        resolvedURL = sourceURL;
    }
    NSString *rawName = resolvedURL.lastPathComponent;
    NSString *urlStem = [rawName stringByDeletingPathExtension];
    NSString *urlExt = [rawName pathExtension];
    NSString *ext = picos_sanitize_ext(urlExt, fallbackExt);
    NSString *stem = reservedStem;
    if (stem == nil) {
        NSString *candidate = (suggestedStem != nil && suggestedStem.length > 0)
            ? picos_strip_matching_ext(suggestedStem, ext)
            : urlStem;
        NSString *base = picos_sanitize_stem(candidate);
        stem = picos_reserve_stem(destDir, base, ext, nil, usedStems);
    }
    NSString *destPath = [destDir stringByAppendingPathComponent:
        [NSString stringWithFormat:@"%@.%@", stem, ext]];
    NSURL *destURL = [NSURL fileURLWithPath:destPath];
    NSFileManager *fm = [NSFileManager defaultManager];
    if (![fm copyItemAtURL:resolvedURL toURL:destURL error:outError]) {
        return nil;
    }
    if (outStem != NULL) {
        *outStem = stem;
    }
    return destPath;
}

@interface PicosPhotosPickerSession : NSObject <PicosPHPickerViewControllerDelegate>
@property (nonatomic, copy) NSString *destDir;
@property (nonatomic, assign) PicosPhotosCallback callback;
@property (nonatomic, assign) void *context;
@property (nonatomic, strong) NSWindow *parentWindow;
@property (nonatomic, strong) NSWindow *sheetWindow;
@property (nonatomic, strong) dispatch_queue_t fileQueue;
@property (nonatomic, strong) NSMutableSet<NSString *> *usedStems;
@property (nonatomic, assign) BOOL didPick;
@property (nonatomic, assign) BOOL finished;
- (void)sheetDidEnd;
@end

static PicosPhotosPickerSession *gActiveSession = nil;

@implementation PicosPhotosPickerSession

- (instancetype)initWithDestDir:(NSString *)destDir
                       callback:(PicosPhotosCallback)callback
                        context:(void *)context
                   parentWindow:(NSWindow *)parentWindow
                    sheetWindow:(NSWindow *)sheetWindow {
    self = [super init];
    if (self != nil) {
        _destDir = [destDir copy];
        _callback = callback;
        _context = context;
        _parentWindow = parentWindow;
        _sheetWindow = sheetWindow;
        _fileQueue = dispatch_queue_create("io.github.asingingbird.picos.photos-copy", DISPATCH_QUEUE_SERIAL);
        _usedStems = [NSMutableSet set];
        _didPick = NO;
        _finished = NO;
    }
    return self;
}

- (void)finishWithPaths:(NSArray<NSString *> *)paths error:(nullable NSString *)errorMsg {
    dispatch_block_t body = ^{
        if (self.finished) {
            return;
        }
        self.finished = YES;
        self.sheetWindow = nil;
        self.parentWindow = nil;
        if (gActiveSession == self) {
            gActiveSession = nil;
        }
        PicosPhotosCallback cb = self.callback;
        void *ctx = self.context;
        self.callback = NULL;
        self.context = NULL;
        if (cb == NULL) {
            return;
        }
        NSUInteger count = paths.count;
        const char **cPaths = NULL;
        if (count > 0) {
            cPaths = (const char **)calloc(count, sizeof(const char *));
            if (cPaths == NULL) {
                cb(ctx, NULL, 0, "out of memory");
                return;
            }
            for (NSUInteger i = 0; i < count; i++) {
                cPaths[i] = [paths[i] UTF8String];
            }
        }
        const char *cErr = (errorMsg != nil) ? [errorMsg UTF8String] : NULL;
        cb(ctx, cPaths, count, cErr);
        free(cPaths);
    };
    if ([NSThread isMainThread]) {
        body();
    } else {
        dispatch_async(dispatch_get_main_queue(), body);
    }
}

- (void)sheetDidEnd {
    if (!self.didPick) {
        [self finishWithPaths:@[] error:nil];
    }
}

- (void)recordError:(NSError *)error into:(NSMutableArray<NSString *> *)errorBox {
    if (error == nil) {
        return;
    }
    dispatch_sync(self.fileQueue, ^{
        if (errorBox.count == 0) {
            NSString *msg = error.localizedDescription ?: @"failed to load item from Photos";
            [errorBox addObject:msg];
        }
    });
}

- (void)loadSingleType:(NSString *)typeId
              provider:(NSItemProvider *)provider
           fallbackExt:(NSString *)fallbackExt
                 index:(NSUInteger)index
                 slots:(NSMutableArray *)slots
              errorBox:(NSMutableArray<NSString *> *)errorBox
                 group:(dispatch_group_t)group {
    NSString *destDir = self.destDir;
    NSString *suggested = provider.suggestedName;
    dispatch_group_enter(group);
    [provider loadFileRepresentationForTypeIdentifier:typeId completionHandler:^(NSURL *url, NSError *error) {
        if (url == nil || error != nil) {
            [self recordError:error into:errorBox];
            dispatch_group_leave(group);
            return;
        }
        dispatch_sync(self.fileQueue, ^{
            NSError *copyErr = nil;
            NSString *destPath = picos_copy_temp_url(url, destDir, suggested, nil, fallbackExt, self.usedStems, nil, &copyErr);
            if (destPath != nil) {
                slots[index] = destPath;
            } else if (copyErr != nil && errorBox.count == 0) {
                [errorBox addObject:(copyErr.localizedDescription ?: @"failed to copy photo")];
            }
        });
        dispatch_group_leave(group);
    }];
}

- (void)loadImageAndMovie:(NSItemProvider *)provider
                    index:(NSUInteger)index
                    slots:(NSMutableArray *)slots
                 errorBox:(NSMutableArray<NSString *> *)errorBox
                    group:(dispatch_group_t)group {
    NSString *destDir = self.destDir;
    NSString *suggested = provider.suggestedName;
    dispatch_group_enter(group);
    [provider loadFileRepresentationForTypeIdentifier:@"public.image" completionHandler:^(NSURL *imgURL, NSError *imgErr) {
        if (imgURL == nil || imgErr != nil) {
            [self recordError:imgErr into:errorBox];
            dispatch_group_leave(group);
            return;
        }
        __block NSString *stem = nil;
        dispatch_sync(self.fileQueue, ^{
            NSError *copyErr = nil;
            NSString *destPath = picos_copy_temp_url(imgURL, destDir, suggested, nil, @"heic", self.usedStems, &stem, &copyErr);
            if (destPath != nil) {
                slots[index] = destPath;
            } else if (copyErr != nil && errorBox.count == 0) {
                [errorBox addObject:(copyErr.localizedDescription ?: @"failed to copy photo")];
            }
        });
        if (stem == nil) {
            dispatch_group_leave(group);
            return;
        }
        NSString *reservedStem = stem;
        [provider loadFileRepresentationForTypeIdentifier:@"public.movie" completionHandler:^(NSURL *vidURL, NSError *vidErr) {
            (void)vidErr;
            if (vidURL != nil) {
                dispatch_sync(self.fileQueue, ^{
                    NSError *copyErr = nil;
                    NSString *vidExt = picos_sanitize_ext([vidURL pathExtension], @"mov");
                    NSString *vidDest = [destDir stringByAppendingPathComponent:
                        [NSString stringWithFormat:@"%@.%@", reservedStem, vidExt]];
                    if (![[NSFileManager defaultManager] fileExistsAtPath:vidDest]) {
                        NSURL *resolved = [vidURL URLByResolvingSymlinksInPath] ?: vidURL;
                        [[NSFileManager defaultManager] copyItemAtURL:resolved
                                                                toURL:[NSURL fileURLWithPath:vidDest]
                                                                error:&copyErr];
                    }
                });
            }
            dispatch_group_leave(group);
        }];
    }];
}

- (void)loadLivePhotoBundle:(NSItemProvider *)provider
                      index:(NSUInteger)index
                      slots:(NSMutableArray *)slots
                   errorBox:(NSMutableArray<NSString *> *)errorBox
                      group:(dispatch_group_t)group {
    NSString *destDir = self.destDir;
    NSString *suggested = provider.suggestedName;
    dispatch_group_enter(group);
    [provider loadFileRepresentationForTypeIdentifier:@"com.apple.live-photo-bundle" completionHandler:^(NSURL *bundleURL, NSError *error) {
        BOOL handled = NO;
        if (bundleURL != nil && error == nil) {
            NSURL *resolvedBundle = [bundleURL URLByResolvingSymlinksInPath] ?: bundleURL;
            NSFileManager *fm = [NSFileManager defaultManager];
            NSArray<NSURL *> *entries = [fm contentsOfDirectoryAtURL:resolvedBundle
                                          includingPropertiesForKeys:@[NSURLIsRegularFileKey]
                                                             options:NSDirectoryEnumerationSkipsHiddenFiles
                                                               error:nil];
            NSURL *imageURL = nil;
            NSURL *videoURL = nil;
            for (NSURL *entry in entries) {
                NSNumber *isRegular = nil;
                [entry getResourceValue:&isRegular forKey:NSURLIsRegularFileKey error:nil];
                if (isRegular != nil && ![isRegular boolValue]) {
                    continue;
                }
                NSString *extLower = [[entry pathExtension] lowercaseString];
                if (imageURL == nil && picos_is_image_ext(extLower)) {
                    imageURL = entry;
                } else if (videoURL == nil && picos_is_video_ext(extLower)) {
                    videoURL = entry;
                }
            }
            if (imageURL != nil) {
                dispatch_sync(self.fileQueue, ^{
                    NSString *imgExt = picos_sanitize_ext([imageURL pathExtension], @"heic");
                    NSString *vidExt = videoURL != nil ? picos_sanitize_ext([videoURL pathExtension], @"mov") : nil;
                    NSString *candidate = (suggested != nil && suggested.length > 0)
                        ? picos_strip_matching_ext(suggested, imgExt)
                        : [[imageURL lastPathComponent] stringByDeletingPathExtension];
                    NSString *baseStem = picos_sanitize_stem(candidate);
                    NSString *stem = picos_reserve_stem(destDir, baseStem, imgExt, vidExt, self.usedStems);
                    NSError *copyErr = nil;
                    NSString *imgDest = [destDir stringByAppendingPathComponent:
                        [NSString stringWithFormat:@"%@.%@", stem, imgExt]];
                    NSURL *resolvedImg = [imageURL URLByResolvingSymlinksInPath] ?: imageURL;
                    if ([fm copyItemAtURL:resolvedImg toURL:[NSURL fileURLWithPath:imgDest] error:&copyErr]) {
                        slots[index] = imgDest;
                        if (videoURL != nil && vidExt != nil) {
                            NSString *vidDest = [destDir stringByAppendingPathComponent:
                                [NSString stringWithFormat:@"%@.%@", stem, vidExt]];
                            NSURL *resolvedVid = [videoURL URLByResolvingSymlinksInPath] ?: videoURL;
                            [fm copyItemAtURL:resolvedVid toURL:[NSURL fileURLWithPath:vidDest] error:nil];
                        }
                    } else if (copyErr != nil && errorBox.count == 0) {
                        [errorBox addObject:(copyErr.localizedDescription ?: @"failed to copy Live Photo")];
                    }
                });
                handled = YES;
            }
        }
        if (handled) {
            dispatch_group_leave(group);
            return;
        }
        // Fallback: try loading public.image (and movie if present) directly.
        if ([provider hasItemConformingToTypeIdentifier:@"public.image"]) {
            if ([provider hasItemConformingToTypeIdentifier:@"public.movie"]) {
                [self loadImageAndMovie:provider index:index slots:slots errorBox:errorBox group:group];
            } else {
                [self loadSingleType:@"public.image" provider:provider fallbackExt:@"heic" index:index slots:slots errorBox:errorBox group:group];
            }
        } else {
            [self recordError:error into:errorBox];
        }
        dispatch_group_leave(group);
    }];
}

- (void)picker:(NSViewController *)picker didFinishPicking:(NSArray *)results {
    self.didPick = YES;
    id<PicosPHPickerViewController> typedPicker = (id<PicosPHPickerViewController>)picker;
    typedPicker.delegate = nil;
    if (self.parentWindow != nil && self.sheetWindow != nil) {
        [self.parentWindow endSheet:self.sheetWindow];
    }
    self.sheetWindow = nil;
    self.parentWindow = nil;

    if (results.count == 0) {
        [self finishWithPaths:@[] error:nil];
        return;
    }

    NSMutableArray *slots = [NSMutableArray arrayWithCapacity:results.count];
    for (NSUInteger i = 0; i < results.count; i++) {
        [slots addObject:[NSNull null]];
    }
    NSMutableArray<NSString *> *errorBox = [NSMutableArray array];
    dispatch_group_t group = dispatch_group_create();

    for (NSUInteger i = 0; i < results.count; i++) {
        id<PicosPHPickerResult> result = results[i];
        NSItemProvider *provider = result.itemProvider;
        if (provider == nil) {
            continue;
        }
        if ([provider hasItemConformingToTypeIdentifier:@"com.apple.live-photo-bundle"]) {
            [self loadLivePhotoBundle:provider index:i slots:slots errorBox:errorBox group:group];
        } else if ([provider hasItemConformingToTypeIdentifier:@"public.image"] &&
                   [provider hasItemConformingToTypeIdentifier:@"public.movie"]) {
            [self loadImageAndMovie:provider index:i slots:slots errorBox:errorBox group:group];
        } else if ([provider hasItemConformingToTypeIdentifier:@"public.image"]) {
            [self loadSingleType:@"public.image" provider:provider fallbackExt:@"heic" index:i slots:slots errorBox:errorBox group:group];
        } else if ([provider hasItemConformingToTypeIdentifier:@"public.movie"]) {
            [self loadSingleType:@"public.movie" provider:provider fallbackExt:@"mov" index:i slots:slots errorBox:errorBox group:group];
        } else if (provider.registeredTypeIdentifiers.count > 0) {
            NSString *firstType = provider.registeredTypeIdentifiers.firstObject;
            [self loadSingleType:firstType provider:provider fallbackExt:@"bin" index:i slots:slots errorBox:errorBox group:group];
        }
    }

    dispatch_group_notify(group, dispatch_get_main_queue(), ^{
        NSMutableArray<NSString *> *paths = [NSMutableArray arrayWithCapacity:slots.count];
        for (id item in slots) {
            if ([item isKindOfClass:[NSString class]]) {
                [paths addObject:item];
            }
        }
        if (paths.count == 0) {
            NSString *message = errorBox.firstObject ?: @"failed to load selected items from Photos";
            [self finishWithPaths:@[] error:message];
        } else {
            [self finishWithPaths:paths error:nil];
        }
    });
}

@end

bool picos_photos_picker_available(void) {
    return picos_load_photos_ui() ? true : false;
}

bool picos_photos_picker_show(
    uintptr_t parent_window_addr,
    const char *dest_dir_utf8,
    PicosPhotosCallback callback,
    void *context
) {
    if (![NSThread isMainThread]) {
        return false;
    }
    if (!picos_load_photos_ui() || dest_dir_utf8 == NULL || callback == NULL || gActiveSession != nil) {
        return false;
    }
    NSString *destDir = [NSString stringWithUTF8String:dest_dir_utf8];
    if (destDir == nil || destDir.length == 0) {
        return false;
    }
    NSWindow *parentWindow = nil;
    for (NSWindow *win in [NSApp windows]) {
        if ((uintptr_t)(__bridge void *)win == parent_window_addr) {
            parentWindow = win;
            break;
        }
    }
    if (parentWindow == nil || parentWindow.attachedSheet != nil) {
        return false;
    }

    Class cfgClass = NSClassFromString(@"PHPickerConfiguration");
    Class vcClass = NSClassFromString(@"PHPickerViewController");
    if (cfgClass == Nil || vcClass == Nil) {
        return false;
    }

    id<PicosPHPickerConfiguration> config = (id<PicosPHPickerConfiguration>)[[cfgClass alloc] init];
    if (config == nil) {
        return false;
    }
    // 1 = PHPickerConfigurationAssetRepresentationModeCurrent
    config.preferredAssetRepresentationMode = 1;
    // 1 = PHPickerConfigurationSelectionOrdered
    config.selection = 1;
    // 0 = unlimited selection
    config.selectionLimit = 0;
    // nil = images, Live Photos, and videos
    config.filter = nil;

    id<PicosPHPickerViewController> picker =
        (id<PicosPHPickerViewController>)[[vcClass alloc] initWithConfiguration:config];
    if (picker == nil) {
        return false;
    }

    NSWindow *sheet = [NSWindow windowWithContentViewController:(NSViewController *)picker];
    sheet.styleMask |= NSWindowStyleMaskResizable;
    [sheet setContentSize:NSMakeSize(840, 620)];
    [sheet setMinSize:NSMakeSize(520, 400)];

    PicosPhotosPickerSession *session =
        [[PicosPhotosPickerSession alloc] initWithDestDir:destDir
                                                 callback:callback
                                                  context:context
                                             parentWindow:parentWindow
                                              sheetWindow:sheet];
    gActiveSession = session;
    picker.delegate = session;

    [parentWindow beginSheet:sheet completionHandler:^(NSModalResponse returnCode) {
        (void)returnCode;
        [session sheetDidEnd];
    }];
    return true;
}
