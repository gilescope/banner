# Hand-written arm64 macOS build of banner. `make`, `make test`, `make install`.
CC := xcrun clang
MINOS := -mmacosx-version-min=14.0
B := build
OBJS := $(B)/cli.o $(B)/msg.o $(B)/objc.o $(B)/state.o $(B)/daemon.o $(B)/gpu.o
FRAMEWORKS := AppKit QuartzCore Metal CoreText CoreGraphics CoreFoundation ImageIO

$(B)/banner: $(OBJS)
	$(CC) $(MINOS) -o $@ $(OBJS) $(addprefix -framework ,$(FRAMEWORKS))

$(B)/%.o: %.s macros.inc | $(B)
	$(CC) $(MINOS) -c -I. -o $@ $<

# The shader and the font are embedded with .incbin.
$(B)/gpu.o: $(B)/strip.metallib ../assets/AudiowideMono.ttf

$(B)/strip.metallib: strip.metal | $(B)
	xcrun metal $(MINOS) -O2 -c $< -o $(B)/strip.air
	xcrun metallib $(B)/strip.air -o $@

$(B)/test_msg: tests/test_msg.c $(B)/msg.o
	$(CC) $(MINOS) -Wall -o $@ $^

$(B):
	mkdir -p $(B)

test: $(B)/test_msg
	$(B)/test_msg

install: $(B)/banner
	install -m 0755 $(B)/banner $(HOME)/.cargo/bin/banner

clean:
	rm -rf $(B)

.PHONY: test install clean
