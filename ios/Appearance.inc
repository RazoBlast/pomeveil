// The glass sheet contains system controls. Pomeveil's WebGL scene remains
// visible behind it. Changes go through the same settings model as the cards.
- (void)appearance {
  settings = [UIScrollView new];
  [settings setContentInsetAdjustmentBehavior:2];
  [settings setHidden:YES];
  [[self view] addSubview:settings];
  largeTitle = text(settings, @"Settings", 33, .47, 0);
  [largeTitle setTextAlignment:0];
  [largeTitle setTextColor:[UIColor labelColor]];
  for (int i = 0; i < 2; i++) {
    surfaces[i] = [[UIVisualEffectView alloc] initWithEffect:[self material]];
    [surfaces[i] setClipsToBounds:YES];
    [[surfaces[i] layer] setCornerRadius:26];
    [settings addSubview:surfaces[i]];
  }
  UIView *upper = [surfaces[0] contentView], *lower = [surfaces[1] contentView];
  NSArray *titles = @[
    @"Appearance", @"Accent color", @"Battery percentage", @"Launch screen",
    @"Reduce motion", @"Liquid Glass", @"Blur", @"Saturation", @"Refraction",
    @"Specular", @"Tint", @"Backdrop", @"Reduce transparency"
  ];
  for (int i = 0; i < 13; i++) {
    BOOL heading = i == 0 || i == 5;
    rows[i] = text(i < 5 ? upper : lower, [titles objectAtIndex:i],
                   heading ? 21 : 16, heading ? .39 : 0, 0);
    [rows[i] setTextAlignment:0];
    [rows[i] setTextColor:[UIColor labelColor]];
  }
  accentCaption = text(upper, @"", 14, 0, 0);
  [accentCaption setTextColor:[UIColor secondaryLabelColor]];
  [accentCaption setTextAlignment:2];
  NSArray *sets = @[
    @[ @"Light", @"Dark" ], @[ @"Clear", @"Regular", @"Frosted" ],
    @[ @"Ribbons", @"Fluted", @"Calm", @"Picture" ]
  ];
  for (int i = 0; i < 3; i++) {
    segments[i] =
        [[UISegmentedControl alloc] initWithItems:[sets objectAtIndex:i]];
    [segments[i] setTag:i];
    [segments[i] addTarget:self
                    action:@selector(segment:)
          forControlEvents:4096];
    [(i ? lower : upper) addSubview:segments[i]];
  }
  int hues[] = {0x2584fa, 0x737985, 0x9856ea, 0xef408b, 0xfc8025, 0xc438cf};
  NSArray *names =
      @[ @"Blue", @"Graphite", @"Purple", @"Pink", @"Orange", @"RazoBlast" ];
  for (int i = 0; i < 6; i++) {
    UIButton *b = swatches[i] = [UIButton buttonWithType:0];
    [b setTag:i];
    [b setAccessibilityLabel:[names objectAtIndex:i]];
    [b setBackgroundColor:rgb(hues[i])];
    [b addTarget:self action:@selector(swatch:) forControlEvents:64];
    [upper addSubview:b];
  }
  for (int i = 0; i < 4; i++) {
    UISwitch *toggle = switches[i] = [UISwitch new];
    [toggle setTag:i];
    [toggle setAccessibilityLabel:[titles objectAtIndex:i == 3 ? 12 : i + 2]];
    [toggle addTarget:self action:@selector(toggle:) forControlEvents:4096];
    [(i < 3 ? upper : lower) addSubview:toggle];
  }
  for (int i = 0; i < 5; i++) {
    UISlider *slider = sliders[i] = [UISlider new];
    [slider setMaximumValue:i == 0 ? 60 : i == 1 ? 300 : 100];
    [slider setTag:i];
    [slider setAccessibilityLabel:[titles objectAtIndex:i + 6]];
    [slider addTarget:self action:@selector(slide:) forControlEvents:4096];
    [slider addTarget:self action:@selector(finishSlide:) forControlEvents:448];
    [lower addSubview:slider];
    readouts[i] = text(lower, @"", 14, 0, 0);
    [readouts[i] setTextAlignment:2];
    [readouts[i] setTextColor:[UIColor secondaryLabelColor]];
  }
  restore = [UIButton buttonWithType:1];
  [restore setTitle:@"Restore desktop look" forState:0];
  [restore addTarget:self action:@selector(restoreLook) forControlEvents:64];
  [upper addSubview:restore];
}
- (void)layoutSettings:(CGSize)size safe:(UIEdgeInsets)safe {
  [settings setFrame:box(0, 0, size.width, size.height)];
  double w = size.width - 32, y = safe.top + 10;
  [largeTitle setFrame:box(20, y, w, 46)];
  y += 58;
  [surfaces[0] setFrame:box(16, y, w, 378)];
  [surfaces[1] setFrame:box(16, y + 394, w, 450)];
  [settings setContentSize:(CGSize){size.width, y + 950 + safe.bottom}];
  [rows[0] setFrame:box(18, 14, w - 36, 32)];
  [segments[0] setFrame:box(16, 56, w - 32, 34)];
  [rows[1] setFrame:box(18, 102, w - 125, 24)];
  [accentCaption setFrame:box(w - 119, 102, 102, 24)];
  double across = (w - 32) / 6, side = across < 42 ? across - 5 : 37;
  for (int i = 0; i < 6; i++) {
    [swatches[i]
        setFrame:box(16 + across * i + (across - side) / 2, 137, side, side)];
    [[swatches[i] layer] setCornerRadius:side / 2];
  }
  for (int i = 0; i < 4; i++) {
    double top = i < 3 ? 188 + 46 * i : 396;
    [rows[i == 3 ? 12 : 2 + i] setFrame:box(18, top, w - 93, 34)];
    [switches[i] setFrame:box(w - 69, top + 2, 51, 31)];
  }
  [restore setFrame:box(18, 326, w - 36, 42)];
  [rows[5] setFrame:box(18, 14, w - 36, 32)];
  [segments[1] setFrame:box(16, 56, w - 32, 34)];
  for (int i = 0; i < 5; i++) {
    double top = 98 + i * 44;
    [rows[6 + i] setFrame:box(18, top, 89, 42)];
    [sliders[i] setFrame:box(110, top, w - 190, 42)];
    [readouts[i] setFrame:box(w - 75, top, 57, 42)];
  }
  [rows[11] setFrame:box(18, 320, w - 36, 26)];
  [segments[2] setFrame:box(14, 352, w - 28, 34)];
}
- (void)segment:(UISegmentedControl *)control {
  long n = [control tag], i = [control selectedSegmentIndex];
  if (n == 2 && i == 3) {
    [control setSelectedSegmentIndex:lastBackdrop];
    UIImagePickerController *picker = [UIImagePickerController new];
    [picker setDelegate:self];
    [self presentViewController:picker animated:YES completion:nil];
    return;
  }
  emit(web, @"segment", [NSString stringWithFormat:@"%ld%ld", n, i]);
}
- (void)imagePickerControllerDidCancel:(UIImagePickerController *)picker {
  [picker dismissViewControllerAnimated:YES completion:nil];
}
- (void)imagePickerController:(UIImagePickerController *)picker
    didFinishPickingMediaWithInfo:(NSDictionary *)info {
  [picker dismissViewControllerAnimated:YES completion:nil];
  UIImage *image = [info objectForKey:UIImagePickerControllerOriginalImage];
  if (!image)
    return;
  NSData *jpeg = UIImageJPEGRepresentation(image, .72);
  if (!jpeg || [jpeg length] > 12000000) {
    emit(web, @"toast", @"Pick a smaller picture.");
    return;
  }
  emit(web, @"photo", [jpeg base64EncodedStringWithOptions:0]);
}
- (void)swatch:(UIButton *)sender {
  emit(web, @"swatch", [NSString stringWithFormat:@"%ld", [sender tag]]);
}
- (void)toggle:(UISwitch *)sender {
  emit(web, @"toggle",
       [NSString
           stringWithFormat:@"%ld%d", [sender tag], [sender isOn] ? 1 : 0]);
}
- (void)slide:(UISlider *)sender {
  int i = (int)[sender tag], value = (int)([sender value] + .5);
  [readouts[i]
      setText:[NSString stringWithFormat:i ? @"%d%%" : @"%d px", value]];
  emit(web, @"slide", [NSString stringWithFormat:@"%d%d", i, value]);
}
- (void)finishSlide:(UISlider *)sender {
  emit(web, @"commit", @"");
}
- (void)restoreLook {
  emit(web, @"restore", @"");
}
- (void)updateSettings:(NSArray *)v {
  if ([v count] != 14)
    return;
  long index = [[v objectAtIndex:0] integerValue];
  if (index < 0 || index >= 6)
    return;
  for (int i = 0; i < 6; i++) {
    [[swatches[i] layer] setBorderColor:[[UIColor labelColor] CGColor]];
    [[swatches[i] layer] setBorderWidth:i == index ? 2 : 0];
    [swatches[i]
        setImage:i == index ? [UIImage systemImageNamed:@"checkmark"] : nil
        forState:0];
    [swatches[i] setTintColor:rgb(0xffffff)];
  }
  [accentCaption setText:[v objectAtIndex:1]];
  [segments[0] setSelectedSegmentIndex:[[v objectAtIndex:2] integerValue]];
  [segments[1] setSelectedSegmentIndex:[[v objectAtIndex:3] integerValue]];
  lastBackdrop = [[v objectAtIndex:4] integerValue];
  [segments[2] setSelectedSegmentIndex:lastBackdrop];
  for (int i = 0; i < 4; i++)
    [switches[i] setOn:[[v objectAtIndex:5 + i] boolValue]];
  for (int i = 0; i < 5; i++) {
    long n = [[v objectAtIndex:9 + i] integerValue];
    if (![sliders[i] isTracking])
      [sliders[i] setValue:(float)n];
    [readouts[i]
        setText:[NSString stringWithFormat:i ? @"%ld%%" : @"%ld px", n]];
  }
}
