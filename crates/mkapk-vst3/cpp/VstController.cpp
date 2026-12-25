#include "VstController.h"

#include "VstBridge.h"
#include "VstView.h"

#include "pluginterfaces/base/ibstream.h"

#include <algorithm>
#include <cstring>

using namespace Steinberg;
using namespace Steinberg::Vst;

tresult PLUGIN_API VstController::initialize(FUnknown* context) {
    tresult result = EditControllerEx1::initialize(context);
    if (result != kResultOk) {
        return result;
    }

    const int32_t count = mkapk_vst3_parameter_count();
    for (int32_t i = 0; i < count; ++i) {
        char16_t name[128];
        mkapk_vst3_parameter_name(i, name, 128);
        parameters.addParameter(reinterpret_cast<TChar*>(name), nullptr,
                                 mkapk_vst3_parameter_step_count(i), mkapk_vst3_parameter_default(i),
                                 ParameterInfo::kCanAutomate,
                                 static_cast<int32>(mkapk_vst3_parameter_id(i)));
    }

    return kResultOk;
}

// Reads what `VstProcessor::getState` writes: one `double` per parameter.
tresult PLUGIN_API VstController::setComponentState(IBStream* state) {
    if (!state) {
        return kResultFalse;
    }
    const int32_t count = mkapk_vst3_parameter_count();
    for (int32_t i = 0; i < count; ++i) {
        double value = 0.0;
        int32 bytesRead = 0;
        state->read(&value, sizeof(double), &bytesRead);
        if (bytesRead != sizeof(double)) {
            break;
        }
        setParamNormalized(mkapk_vst3_parameter_id(i), value);
    }
    return kResultOk;
}

tresult PLUGIN_API VstController::setParamNormalized(ParamID id, ParamValue value) {
    const tresult result = EditControllerEx1::setParamNormalized(id, value);
    if (result == kResultOk) {
        for (VstEditorView* view : openViews) {
            view->parameterChanged(id, value);
        }
    }
    return result;
}

void VstController::viewOpened(VstEditorView* view) {
    openViews.push_back(view);
}

void VstController::viewClosed(VstEditorView* view) {
    openViews.erase(std::remove(openViews.begin(), openViews.end(), view), openViews.end());
}

IPlugView* PLUGIN_API VstController::createView(FIDString name) {
    if (!name || std::strcmp(name, ViewType::kEditor) != 0) {
        return nullptr;
    }
    return new VstEditorView(this);
}

tresult PLUGIN_API VstController::getMidiControllerAssignment(int32 busIndex, int16 /*channel*/,
                                                                CtrlNumber midiControllerNumber,
                                                                ParamID& id) {
    // This crate's MIDI-CC automation is global (all channels), single bus.
    if (busIndex != 0) {
        return kResultFalse;
    }
    uint32_t paramId = 0;
    if (mkapk_vst3_midi_cc_to_param(midiControllerNumber, &paramId)) {
        id = paramId;
        return kResultTrue;
    }
    return kResultFalse;
}

tresult PLUGIN_API VstController::queryInterface(const TUID iid, void** obj) {
    QUERY_INTERFACE(iid, obj, IMidiMapping::iid, IMidiMapping)
    return EditControllerEx1::queryInterface(iid, obj);
}
