#!/usr/bin/env python3
"""Prints CEF's own build settings for macOS (arm64) or Windows (x64), which its script only gives there.
usage: cross-args.py CEF_FOLDER mac|windows   ($GN_DEFINES as for CEF's scripts)"""
import sys

sys.path.insert(0, sys.argv[1] + '/tools')
import gn_args

gn_args.platform, gn_args.machine = sys.argv[2], {'mac': 'arm64', 'windows': 'amd64'}[sys.argv[2]]
configs = gn_args.GetAllPlatformConfigs({}, True)
print(gn_args.GetConfigFileContents(configs[{'mac': 'Release_GN_arm64', 'windows': 'Release_GN_x64'}[sys.argv[2]]]))
