#!/usr/bin/env python3
"""Prints CEF's own build settings for macOS (arm64), which its script only gives on a Mac.
usage: mac-args.py CEF_FOLDER   ($GN_DEFINES as for CEF's scripts)"""
import sys

sys.path.insert(0, sys.argv[1] + '/tools')
import gn_args

gn_args.platform, gn_args.machine = 'mac', 'arm64'
print(gn_args.GetConfigFileContents(gn_args.GetAllPlatformConfigs({}, True)['Release_GN_arm64']))
